//! Política de ejecución de comandos de shell: lista blanca, lista negra y envoltorios.
//!
//! Por qué existe esto: cuando un comando se evalúa contra una lista negra por su
//! primer token, el bloqueo se evade en un segundo. "env rm -rf /", "command -p rm",
//! "exec -a innocent sudo rm" o un "rm" con la barra escapada pasan todos el filtro
//! si el filtro solo mira el principio de la cadena. Este módulo hace tres cosas:
//!
//! 1. Detecta la sintaxis de shell que encadena o redirige (";", "|", "&", "<", ">",
//!    "(", ")", el acento grave, "$(...)", la expansión con llaves y el salto de
//!    línea), que es la vía habitual para encadenar un segundo comando en una línea
//!    que "solo" contiene uno permitido.
//! 2. Desenvuelve los envoltorios ("env", "command", "exec") con sus opciones, para
//!    que el comando real sea el que se compara con la lista.
//! 3. Compara el nombre base del comando real (sin directorio) y el comando tal cual,
//!    de modo que "/bin/rm" y "rm" bloquean igual.
//!
//! Es lógica pura: no toca el sistema de ficheros ni el entorno. El módulo que la
//! consume decide qué hacer con el veredicto; "rust-core/src/tool_policy.rs" es el
//! sitio natural para conectarla a la auditoría de herramientas.
//!
//! Procedencia de la idea: XRSec/Aura, fichero "src-tauri/src/security.rs"
//! (símbolos "has_restricted_shell_syntax" y "validate_shell_policy"). Ese repositorio
//! NO publica licencia, así que no hay cesión de derechos: esto NO es una copia, es una
//! reimplementación de la idea con otra estructura y otro vocabulario.

use std::collections::HashSet;

/// Cuánto se puede anidar el envoltorio de un envoltorio antes de rendirse.
///
/// Con 32 niveles nadie llega: sirve para que una cadena patológica no se procese
/// sin fin.
const MAX_WRAPPER_DEPTH: usize = 32;

/// El acento grave: en shell ejecuta lo que va entrecomillado.
const ACCENTO_GRAVE: char = 96 as char;

/// Modo de la política de shell que se quiere aplicar a un comando.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellPolicy {
    /// Se acepta cualquier comando. Solo se devuelve su nombre base.
    Unrestricted,
    /// Solo pasan los comandos de la lista blanca.
    Allowlist,
    /// Pasa todo menos lo que esté en la lista negra.
    Denylist,
}

impl ShellPolicy {
    /// Convierte el texto de configuración en modo de política.
    ///
    /// Acepta los nombres canónicos ("unrestricted", "allowlist", "denylist") y los
    /// alias que usa el resto del daemon ("off", "on", "warn").
    pub fn parse(value: &str) -> Result<Self, ShellPolicyError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "unrestricted" | "off" | "false" => Ok(Self::Unrestricted),
            "allowlist" => Ok(Self::Allowlist),
            "denylist" | "on" | "true" | "block" => Ok(Self::Denylist),
            other => Err(ShellPolicyError::UnknownPolicy(other.to_string())),
        }
    }

    /// Nombre canónico del modo, para escribirlo en configuración o en un informe.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unrestricted => "unrestricted",
            Self::Allowlist => "allowlist",
            Self::Denylist => "denylist",
        }
    }
}

/// Por qué se rechaza un comando.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellPolicyError {
    /// El comando estaba vacío o era solo espacios.
    EmptyCommand,
    /// El nombre de la política no es ninguno de los conocidos.
    UnknownPolicy(String),
    /// El comando encadena, redirige, agrupa o sustituye: sintaxis no permitida.
    RestrictedSyntax,
    /// El comando no está en la lista blanca.
    NotAllowed(String),
    /// El comando está en la lista negra.
    Blocked(String),
    /// El comando se construye con una variable, así que no se puede saber cuál es.
    DynamicExpansion,
    /// Hay demasiados envoltorios anidados.
    WrapperNesting,
}

impl std::fmt::Display for ShellPolicyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyCommand => write!(f, "el comando está vacío"),
            Self::UnknownPolicy(name) => write!(f, "política de shell desconocida: {name}"),
            Self::RestrictedSyntax => write!(
                f,
                "el comando encadena, redirige, agrupa o sustituye, y eso no se permite con esta política"
            ),
            Self::NotAllowed(name) => write!(f, "el comando '{name}' no está en la lista blanca"),
            Self::Blocked(name) => write!(f, "el comando '{name}' está en la lista negra"),
            Self::DynamicExpansion => write!(
                f,
                "el comando se construye con una variable, así que no se puede comprobar cuál es"
            ),
            Self::WrapperNesting => write!(f, "demasiados envoltorios de comando anidados"),
        }
    }
}

impl std::error::Error for ShellPolicyError {}

/// Una palabra del comando ya tokenizada.
#[derive(Debug, Clone)]
struct Word {
    /// El texto de la palabra, sin comillas y sin escapes resueltos.
    text: String,
    /// Si contiene un signo de dólar que la shell expande.
    expandable: bool,
    /// Si tiene forma de asignación de entorno ("NOMBRE=valor").
    assignment: bool,
}

/// Divide una línea de shell en palabras, entendiendo comillas y escapes.
///
/// No es un parser de shell completo: no resuelve expansiones, ni tuberías, ni
/// sustituciones. Solo deja cada palabra con su texto y dos marcas (si se expande y
/// si es asignación), que es lo que necesita la comprobación de política.
fn tokenize(command: &str) -> Vec<Word> {
    let chars: Vec<char> = command.chars().collect();
    let mut words: Vec<Word> = Vec::new();
    let mut index = 0;

    while index < chars.len() {
        while index < chars.len() && chars[index].is_whitespace() {
            index += 1;
        }
        if index >= chars.len() {
            break;
        }

        let mut text = String::new();
        let mut expandable = false;
        let mut assignment = false;
        let mut quote: Option<char> = None;
        let mut escaped = false;
        let mut plain_before_eq = true;
        let mut saw_eq = false;

        while index < chars.len() {
            let ch = chars[index];
            if escaped {
                text.push(ch);
                escaped = false;
                if !saw_eq {
                    plain_before_eq = false;
                }
                index += 1;
                continue;
            }
            if ch == '\\' && quote != Some('\'') {
                escaped = true;
                if !saw_eq {
                    plain_before_eq = false;
                }
                index += 1;
                continue;
            }
            match quote {
                Some('\'') => {
                    if ch == '\'' {
                        quote = None;
                    } else {
                        text.push(ch);
                    }
                }
                Some('"') => {
                    if ch == '"' {
                        quote = None;
                    } else {
                        if ch == '$' {
                            expandable = true;
                        }
                        text.push(ch);
                    }
                }
                None => {
                    if ch.is_whitespace() {
                        break;
                    }
                    if ch == '\'' || ch == '"' {
                        quote = Some(ch);
                        if !saw_eq {
                            plain_before_eq = false;
                        }
                    } else {
                        if ch == '$' {
                            expandable = true;
                        }
                        if ch == '=' && !saw_eq {
                            saw_eq = true;
                            assignment = plain_before_eq && is_shell_identifier(&text);
                        }
                        text.push(ch);
                    }
                }
                _ => unreachable!(),
            }
            index += 1;
        }

        words.push(Word {
            text,
            expandable,
            assignment,
        });
    }

    words
}

/// Un identificador de shell: letra o "_" al principio, y después letras, dígitos o "_".
fn is_shell_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

/// Nombre base de un comando: lo que va detrás de la última barra.
fn command_basename(word: &str) -> &str {
    word.rsplit(['/', '\\']).next().unwrap_or(word)
}

/// Detecta sintaxis de shell que encadena o redirige.
///
/// Se consideran peligrosos ";", "|", "&", "<", ">", "(", ")", el acento grave, la
/// sustitución "$(...)", la expansión con llaves y el salto de línea. Dentro de
/// comillas simples no hay nada peligroso; dentro de comillas dobles solo cuentan
/// el acento grave y las sustituciones con signo de dólar.
pub fn has_restricted_shell_syntax(command: &str) -> bool {
    let chars: Vec<char> = command.chars().collect();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut index = 0;

    while index < chars.len() {
        let ch = chars[index];
        if ch == '\n' || ch == '\r' {
            return true;
        }
        if escaped {
            escaped = false;
            index += 1;
            continue;
        }
        if ch == '\\' && quote != Some('\'') {
            escaped = true;
            index += 1;
            continue;
        }
        match quote {
            Some('\'') => {
                if ch == '\'' {
                    quote = None;
                }
            }
            Some('"') => {
                if ch == '"' {
                    quote = None;
                } else if ch == ACCENTO_GRAVE
                    || (ch == '$' && matches!(chars.get(index + 1), Some('(' | '{')))
                {
                    return true;
                }
            }
            None => match ch {
                '\'' | '"' => quote = Some(ch),
                ';' | '|' | '&' | '<' | '>' | '(' | ')' => return true,
                ACCENTO_GRAVE => return true,
                '$' if matches!(chars.get(index + 1), Some('(' | '{' | '\'')) => return true,
                _ => {}
            },
            _ => unreachable!(),
        }
        index += 1;
    }

    false
}

/// Quita de la cabeza de la lista las asignaciones de entorno ("FOO=1").
fn skip_assignments(words: &mut Vec<Word>) {
    while words.first().is_some_and(|word| word.assignment) {
        words.remove(0);
    }
}

/// Consume las opciones de "env" y deja las palabras del comando real.
///
/// "env" acepta opciones con valor ("-u NAME", "-C DIR", "--unset=NAME", "-S CADENA")
/// y sin valor ("-i"). "--split-string" divide su valor en palabras, que se anteponen
/// a las que ya quedaban.
fn consume_env_options(words: &mut Vec<Word>) {
    while let Some(front) = words.first() {
        let arg = front.text.as_str();
        if arg == "--" {
            words.remove(0);
            return;
        }
        if arg == "--split-string" {
            words.remove(0);
            if words.is_empty() {
                return;
            }
            let script = words.remove(0).text;
            let mut split = tokenize(&script);
            split.append(words);
            *words = split;
            return;
        }
        if let Some(rest) = arg.strip_prefix("--split-string=").map(str::to_string) {
            words.remove(0);
            let mut split = tokenize(&rest);
            split.append(words);
            *words = split;
            return;
        }
        if arg == "--unset" || arg == "-u" {
            words.remove(0);
            if !words.is_empty() {
                words.remove(0);
            }
            continue;
        }
        if arg.starts_with("--unset=") {
            words.remove(0);
            continue;
        }
        if arg == "-C" || arg == "--chdir" {
            words.remove(0);
            if !words.is_empty() {
                words.remove(0);
            }
            continue;
        }
        if arg.starts_with("--chdir=") {
            words.remove(0);
            continue;
        }
        if arg == "-S" {
            words.remove(0);
            if words.is_empty() {
                return;
            }
            let script = words.remove(0).text;
            let mut split = tokenize(&script);
            split.append(words);
            *words = split;
            return;
        }
        if arg.starts_with('-') && arg.len() > 1 {
            words.remove(0);
            continue;
        }
        return;
    }
}

/// Consume las opciones de "command" ("-p", "-v", "-V").
fn consume_command_options(words: &mut Vec<Word>) {
    while let Some(front) = words.first() {
        let arg = front.text.as_str();
        if arg == "--" {
            words.remove(0);
            return;
        }
        if arg.starts_with('-') && arg.len() > 1 {
            words.remove(0);
            continue;
        }
        return;
    }
}

/// Consume las opciones de "exec" ("-a ARG0", "-c", "-l").
fn consume_exec_options(words: &mut Vec<Word>) {
    while let Some(front) = words.first() {
        let arg = front.text.as_str();
        if arg == "--" {
            words.remove(0);
            return;
        }
        if arg == "-a" {
            words.remove(0);
            if !words.is_empty() {
                words.remove(0);
            }
            continue;
        }
        if arg.starts_with('-') && arg.len() > 1 {
            words.remove(0);
            continue;
        }
        return;
    }
}

/// Desenvuelve "env", "command" y "exec" hasta dejar el comando real.
///
/// Devuelve las palabras del comando real. Si el comando se construye con una
/// variable, la comprobación de expansión la hace quien llama.
fn unwrap_command(words: Vec<Word>) -> Result<Vec<Word>, ShellPolicyError> {
    let mut words = words;
    for _ in 0..MAX_WRAPPER_DEPTH {
        skip_assignments(&mut words);
        let Some(first) = words.first() else {
            return Ok(words);
        };
        let base = command_basename(&first.text);
        match base {
            "env" => {
                words.remove(0);
                consume_env_options(&mut words);
            }
            "command" => {
                words.remove(0);
                consume_command_options(&mut words);
            }
            "exec" => {
                words.remove(0);
                consume_exec_options(&mut words);
            }
            _ => return Ok(words),
        }
    }
    Err(ShellPolicyError::WrapperNesting)
}

/// Valida un comando contra la política y devuelve el nombre base del comando real.
///
/// En modo "Unrestricted" solo se devuelve el nombre base. En modo "Allowlist" el
/// comando tiene que estar en la lista blanca. En modo "Denylist" el comando no puede
/// estar en la lista negra, y la sintaxis de encadenado está prohibida en los dos
/// modos cerrados.
pub fn validate_shell_command(
    command: &str,
    policy: ShellPolicy,
    allowlist: &HashSet<String>,
    denylist: &HashSet<String>,
) -> Result<String, ShellPolicyError> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err(ShellPolicyError::EmptyCommand);
    }

    let words = tokenize(trimmed);
    if words.is_empty() {
        return Err(ShellPolicyError::EmptyCommand);
    }

    match policy {
        ShellPolicy::Unrestricted => {
            let mut words = words;
            skip_assignments(&mut words);
            let first = words.first().ok_or(ShellPolicyError::EmptyCommand)?;
            Ok(command_basename(&first.text).to_string())
        }
        ShellPolicy::Allowlist => {
            if has_restricted_shell_syntax(trimmed) {
                return Err(ShellPolicyError::RestrictedSyntax);
            }
            let mut words = words;
            skip_assignments(&mut words);
            let first = words
                .first()
                .ok_or(ShellPolicyError::EmptyCommand)?
                .text
                .clone();
            let effective = unwrap_command(words)?;
            let effective_base = effective
                .first()
                .map(|word| command_basename(&word.text).to_string())
                .unwrap_or_default();
            let first_base = command_basename(&first).to_string();
            if allowlist.contains(&effective_base) || allowlist.contains(&first_base) {
                Ok(effective_base)
            } else {
                Err(ShellPolicyError::NotAllowed(effective_base))
            }
        }
        ShellPolicy::Denylist => {
            if has_restricted_shell_syntax(trimmed) {
                return Err(ShellPolicyError::RestrictedSyntax);
            }
            let effective = unwrap_command(words)?;
            let Some(first) = effective.first() else {
                return Err(ShellPolicyError::EmptyCommand);
            };
            if first.expandable {
                return Err(ShellPolicyError::DynamicExpansion);
            }
            let base = command_basename(&first.text).to_string();
            if denylist.contains(&first.text) || denylist.contains(&base) {
                return Err(ShellPolicyError::Blocked(base));
            }
            Ok(base)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deny(names: &[&str]) -> HashSet<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    fn allow(names: &[&str]) -> HashSet<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn la_lista_negra_no_se_evade_con_envoltorios() {
        let allowlist = HashSet::new();
        let denylist = deny(&["rm", "sudo"]);
        let casos = [
            "rm -rf /",
            "/bin/rm -rf /",
            "./rm file.txt",
            "'rm' file.txt",
            "\"rm\" file.txt",
            "\\rm file.txt",
            "r\\m file.txt",
            "'r'm file.txt",
            "/bin/'rm' file.txt",
            "FOO=1 BAR=\"a b\" /bin/rm -rf",
            "env rm -rf",
            "env -i -u HOME PATH=/bin /bin/rm",
            "env -S \"/bin/rm -rf\"",
            "env --split-string \"/bin/rm -rf\"",
            "command -p /bin/rm",
            "exec -a decoy /usr/bin/sudo",
            "FOO=1 command -p env -i \\rm -rf",
        ];
        for caso in casos {
            let resultado =
                validate_shell_command(caso, ShellPolicy::Denylist, &allowlist, &denylist);
            assert!(
                resultado.is_err(),
                "'{caso}' deberia estar bloqueado y devolvio {resultado:?}"
            );
        }
    }

    #[test]
    fn la_lista_negra_deja_pasar_los_comandos_normales() {
        let allowlist = HashSet::new();
        let denylist = deny(&["rm", "sudo"]);
        for caso in [
            "echo ok",
            "FOO=1 echo ok",
            "env echo ok",
            "command -v echo",
            "echo $HOME",
            "ls -la /tmp",
        ] {
            let resultado =
                validate_shell_command(caso, ShellPolicy::Denylist, &allowlist, &denylist);
            assert!(resultado.is_ok(), "'{caso}' deberia pasar: {resultado:?}");
        }
    }

    #[test]
    fn la_lista_blanca_rechaza_el_encadenado_y_la_sustitucion() {
        let allowlist = allow(&["echo"]);
        let denylist = HashSet::new();
        assert!(
            validate_shell_command("echo ok", ShellPolicy::Allowlist, &allowlist, &denylist)
                .is_ok()
        );
        let grave = 96u8 as char;
        let con_accento_grave = format!("echo {grave}uname{grave}");
        let con_expansion = ["echo \"$", "{HOME}\""].concat();
        let con_escapes = "echo $'\\x72\\x6d'";
        for caso in [
            "echo ok; uname -a",
            "echo ok | tee /tmp/x",
            "echo ok && uname -a",
            "echo $(uname)",
            con_accento_grave.as_str(),
            con_expansion.as_str(),
            con_escapes,
            "echo ok > /tmp/x",
        ] {
            assert!(
                validate_shell_command(caso, ShellPolicy::Allowlist, &allowlist, &denylist)
                    .is_err(),
                "'{caso}' deberia rechazarse"
            );
        }
        // Lo que va entre comillas simples es texto, no sintaxis.
        assert!(validate_shell_command(
            "echo 'a;b'",
            ShellPolicy::Allowlist,
            &allowlist,
            &denylist
        )
        .is_ok());
        let con_llaves = ["echo '", "{HOME}'"].concat();
        assert!(validate_shell_command(
            con_llaves.as_str(),
            ShellPolicy::Allowlist,
            &allowlist,
            &denylist
        )
        .is_ok());
    }

    #[test]
    fn la_lista_blanca_tambien_rechaza_lo_que_no_esta() {
        let allowlist = allow(&["echo"]);
        let denylist = HashSet::new();
        assert!(
            validate_shell_command("rm -rf /", ShellPolicy::Allowlist, &allowlist, &denylist)
                .is_err()
        );
        // "env" no puede servir de trampolín para colar un comando fuera de la lista.
        assert!(validate_shell_command(
            "env rm -rf /",
            ShellPolicy::Allowlist,
            &allowlist,
            &denylist
        )
        .is_err());
    }

    #[test]
    fn un_comando_ariable_en_posicion_de_comando_no_se_puede_comprobar() {
        let allowlist = HashSet::new();
        let denylist = deny(&["rm"]);
        assert_eq!(
            validate_shell_command("A=rm $A", ShellPolicy::Denylist, &allowlist, &denylist),
            Err(ShellPolicyError::DynamicExpansion)
        );
    }

    #[test]
    fn el_modo_sin_restricciones_devuelve_el_nombre_base() {
        let allowlist = HashSet::new();
        let denylist = HashSet::new();
        assert_eq!(
            validate_shell_command(
                "/usr/bin/env FOO=1 /bin/ls -la",
                ShellPolicy::Unrestricted,
                &allowlist,
                &denylist
            )
            .unwrap(),
            "env"
        );
    }

    #[test]
    fn la_politica_se_parsea_con_sus_alias() {
        assert_eq!(
            ShellPolicy::parse("denylist").unwrap(),
            ShellPolicy::Denylist
        );
        assert_eq!(ShellPolicy::parse("ON").unwrap(), ShellPolicy::Denylist);
        assert_eq!(
            ShellPolicy::parse("allowlist").unwrap(),
            ShellPolicy::Allowlist
        );
        assert_eq!(
            ShellPolicy::parse("off").unwrap(),
            ShellPolicy::Unrestricted
        );
        assert!(matches!(
            ShellPolicy::parse("inventada"),
            Err(ShellPolicyError::UnknownPolicy(_))
        ));
    }

    #[test]
    fn un_comando_vacio_se_rechaza() {
        let allowlist = HashSet::new();
        let denylist = HashSet::new();
        assert_eq!(
            validate_shell_command("   ", ShellPolicy::Denylist, &allowlist, &denylist),
            Err(ShellPolicyError::EmptyCommand)
        );
    }
}
