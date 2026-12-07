//! F3 — adaptadores concretos del bucle agéntico.
//!
//! They connect the core (`agent_loop.rs`) with what already exists in the project
//! **without touching other agents' modules**:
//!
//! * `ProvidersBackend`: habla con `providers::execute_chat` (W6) como
//! chat backend.  If the call **drops and local fallback is used**,
//! reports as **supplier failure** so that the circuit breaker learns
//! (and do not repeat the same supplier).
//! * `ServiceBusRouter`: enruta la petición al nodo/servicio correcto
//!   usando el `service_bus` (W6): `ServiceBus::select(TaskType)`.
//!
//! The kernel does not depend on these adapters: they are implementations of the
//! traits `ChatBackend` y `Router` ⇒ se pueden sustituir en tests.

use crate::agent_loop::{ChatBackend, ChatOutcome, ProviderRef, Router};
use crate::providers;
use crate::service_bus::{ServiceBus, TaskType};

/// Backend de chat sobre `providers::execute_chat`.
pub struct ProvidersBackend {
    /// Tope de tokens de la respuesta.
    pub max_tokens: u32,
    /// System prompt (optional).  It should **never** contain credentials.
    pub system: Option<String>,
}

impl Default for ProvidersBackend {
    fn default() -> Self {
        ProvidersBackend {
            // MEASURED (2026-12-04): the ceiling of the tokens of the
            // answer was a constant; now the knob decides.
            max_tokens: crate::effective_config::u64_de("agente.max_tokens_backend", 1024).max(1)
                as u32,
            system: None,
        }
    }
}

impl ChatBackend for ProvidersBackend {
    fn chat(&mut self, provider: &ProviderRef, prompt: &str) -> Result<ChatOutcome, String> {
        let r = providers::execute_chat(
            prompt,
            Some(provider.model.as_str()),
            None,
            self.system.as_deref(),
            self.max_tokens,
        );
        // `execute_chat` does not return error: when the provider goes down it uses the
        // fallback local y lo marca con `fallback_used`.  Para el bucle eso
        // IT IS a failure of the supplier (thus the breaker penalizes it and the chain
        // move on to the next instead of staying believing that everything is fine).
        if r.fallback_used {
            return Err(format!(
                "el proveedor {} cayo y se uso el fallback local",
                provider.id
            ));
        }
        if r.reply.trim().is_empty() {
            return Err(format!(
                "el proveedor {} devuelve una respuesta vacia",
                provider.id
            ));
        }
        Ok(ChatOutcome {
            reply: r.reply,
            // `execute_chat` no expone los tokens del prompt: se contabilizan
            // 0 (=> the cost comes out of the output; the `PriceBook` documents it).
            tokens_used: r.tokens_used,
            prompt_tokens: 0,
            latency_ms: r.latency_ms,
            model_id: r.model_id,
        })
    }
}

/// Meta-agent router over `service_bus`.
pub struct ServiceBusRouter {
    pub bus: ServiceBus,
}

impl ServiceBusRouter {
    pub fn new(bus: ServiceBus) -> Self {
        ServiceBusRouter { bus }
    }
}

/// Translates the free task type name to the `TaskType` of the bus.
pub fn task_type_of(name: &str) -> TaskType {
    match name.trim().to_lowercase().as_str() {
        "build" | "code" | "codigo" => TaskType::Build,
        "analysis" | "analisis" | "re" => TaskType::Analysis,
        "writing" | "texto" | "redaccion" => TaskType::Writing,
        _ => TaskType::Inference,
    }
}

impl Router for ServiceBusRouter {
    /// Routes to the service that the bus chooses for that type of task.  If the bus
    /// has none, the fallback **string** is returned (so that the
    /// loop can try the following) ⇒ if there is nothing, `None`.
    fn route(&self, _provider: &str, task_type: &str) -> Option<String> {
        let sel = self.bus.select(task_type_of(task_type));
        sel.chosen.or_else(|| sel.chain.first().cloned())
    }
}

/// Backup Router: Apply the fixed criterion "claim a task from the
/// board" using a latch that the caller connects to the actual board.
pub struct FixedTaskRouter<F>
where
    F: Fn() -> Option<String>,
{
    pub next_free_task: F,
}

impl<F> Router for FixedTaskRouter<F>
where
    F: Fn() -> Option<String>,
{
    fn route(&self, provider: &str, task_type: &str) -> Option<String> {
        Some(format!("{}::{}", provider, task_type))
    }

    fn fixed_fallback_task(&self) -> Option<String> {
        (self.next_free_task)()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_loop::Action;

    #[test]
    fn el_tipo_de_tarea_se_traduce() {
        assert!(matches!(task_type_of("build"), TaskType::Build));
        assert!(matches!(task_type_of("RE"), TaskType::Analysis));
        assert!(matches!(
            task_type_of("cualquier cosa"),
            TaskType::Inference
        ));
    }

    #[test]
    fn el_router_de_reserva_aplica_el_criterio_fijo() {
        let r = FixedTaskRouter {
            next_free_task: || Some("t-42".to_string()),
        };
        assert_eq!(r.fixed_fallback_task().as_deref(), Some("t-42"));
        assert!(r.route("p1", "vision").is_some());
        // Without a free task, the fixed criterion is to remain silent (never invent).
        let r2 = FixedTaskRouter {
            next_free_task: || None,
        };
        assert!(r2.fixed_fallback_task().is_none());
    }

    #[test]
    fn el_comando_del_shell_se_saca_de_los_args() {
        let a = Action::Tool {
            name: "shell".to_string(),
            args: "{\"cmd\":\"ls -la\"}".to_string(),
        };
        let cmd = crate::persistent_shell::ShellToolExecutor::command_of(&a);
        assert_eq!(cmd, "ls -la");
    }
}
