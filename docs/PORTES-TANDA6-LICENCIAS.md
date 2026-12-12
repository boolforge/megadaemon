# Licenses and attribution of batch 6 ports


> **What this is:** The licenses and the attribution notices of the batch 6 ports, per file.
> **Who should read it:** anyone who exposes the daemon to a network, or who handles a credential.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

Los ficheros de codigo trasplantados a MegaDaemon proceden de repos de
terceros. Este documento es el aviso de atribucion del daemon para esos
puertos: patron el de `docs/ACP_VENDOR_LICENSE.md`.

Criterio de la licencia (medido, no supuesto):

* se lee el **LICENSE de la RAIZ** del repo, por su **cabecera** (primeros
  400 caracteres); nunca el cuerpo (el parrafo 13 de GPL-3.0 menciona GNU
  AFFERO y un grep ingenuo lo etiqueta AGPL), nunca un LICENSE vendorizado
  (subcrate o carpeta de fuentes incrustadas).
* **Apache-2.0** exige NOTICE + aviso + declaracion de modificacion.
* **MIT** exige conservar el aviso de copyright.

---

## `rust-core/src/quota_pool.rs`

| campo | valor |
|---|---|
| modulo trasplantado | `rust-core/src/quota_pool.rs` |
| proyecto upstream | `ugurboz/openchef` |
| licencia | Apache-2.0 |
| destino en el daemon | `rust-core/src/quota_guard.rs` |
| fichero upstream | `crates/openchef-api/src/quota.rs` (PoolQuota / QuotaResult / ProbeStatus) |
| fichero upstream | `crates/openchef-quota/src/health.rs` (Health / health_of) |
| sha256 del fichero upstream | `e24780f90f66e176e002e54c6ff1ea8ec7099d906955c52a76240f90aec41144` |

### Aviso de atribucion (Apache-2.0, apartado 4)

```
Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

    http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS, WITHOUT
WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied. See the
License for the specific language governing permissions and limitations under
the License.
```

El aviso de copyright del upstream va en el LICENSE de su repo; el
estado modificado se declara aqui (Apache-2.0, apartado 4.b).

### Modificaciones

* el modelo de informe de cuotas se escribe en espanol y con epoch en
  segundos (el daemon no depende del crate `time`);
* los tipos `State` / `Health` del crate propio del upstream son
  tipos nuevos y autocontenidos (el modulo no depende de ningun otro);
* las funciones pasan a llamarse `salud_de` / `salud`.

---

## `rust-core/src/agent_debate.rs`

| campo | valor |
|---|---|
| modulo trasplantado | `rust-core/src/agent_debate.rs` |
| proyecto upstream | `ugurboz/openchef` |
| licencia | Apache-2.0 |
| destino en el daemon | `rust-core/src/agent_mejora.rs` |
| fichero upstream | `crates/openchef-core/src/debate.rs` (Debate / DebateDepth / MAX_CRITICS / MAX_ROUNDS) |
| sha256 del fichero upstream | `8e289d1bcd87504d1187ff644f0cc1cfe4e6dd32ba51507190fbe6daf0826924` |

### Aviso de atribucion (Apache-2.0, apartado 4)

```
Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

    http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS, WITHOUT
WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied. See the
License for the specific language governing permissions and limitations under
the License.
```

El aviso de copyright del upstream va en el LICENSE de su repo; el
estado modificado se declara aqui (Apache-2.0, apartado 4.b).

### Modificaciones

* `Importance` del upstream pasa a `Importancia` propia (el daemon no
  tiene ese tipo);
* los nombres de campo se conservan (van en la configuracion del daemon);
* los problemas se devuelven como lista: ni `unwrap` ni `panic`.

---

## `rust-core/src/quota_saldos.rs`

| campo | valor |
|---|---|
| modulo trasplantado | `rust-core/src/quota_saldos.rs` |
| proyecto upstream | `mizaawa/ZakoProxyCLI` |
| licencia | MIT |
| destino en el daemon | `rust-core/src/quota_guard.rs` |
| fichero upstream | `src/providers/balances.rs` (SessionLocks / run_balance_refresh / balance_timer) |
| sha256 del fichero upstream | `99118ff6a1bffe39763e1d14d95769123983100127c38a99558c1045efd6d274` |

### Aviso de atribucion (MIT)

```
MIT License

Copyright (c) the authors of mizaawa/ZakoProxyCLI

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

### Modificaciones

* el candado asincrono (`tokio::sync::Mutex`) pasa a uno sincrono con la API de
  cierre (`con_candado`): el candado no sale nunca del daemon cogido;
* el intervalo de tokio con `MissedTickBehavior::Skip` pasa a `RelojRefresco`,
  que hace el mismo calculo con aritmetica (los ticks perdidos se saltan).

---

## `crates/gates/src/aprobaciones.rs`

| campo | valor |
|---|---|
| modulo trasplantado | `crates/gates/src/aprobaciones.rs` |
| proyecto upstream | `WiggidyW/diverge-grok-bot-unofficial` |
| licencia | MIT |
| destino en el daemon | `rust-core/src/gates.rs` |
| fichero upstream | `grok-bot-unofficial-agent/src/approvals.rs` (Approval / Approvals / text) |
| sha256 del fichero upstream | `145f60621d22f294b7ab9dae5f0c90c454056e315153bc9bcb2bee09dba174da` |

### Aviso de atribucion (MIT)

```
MIT License

Copyright (c) the authors of WiggidyW/diverge-grok-bot-unofficial

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

### Modificaciones

* el upstream es asincrono (tokio + `Notify`) y este crate es SIN DEPENDENCIAS:
  aqui se decide QUE ACCION toca y la hace el llamante; las cuatro reglas
  son las mismas;
* el texto de la peticion va en espanol y el comando se encierra en una
  valla mas larga que cualquier serie de acentos graves del propio comando.

---

## `rust-core/src/key_admission.rs`

| campo | valor |
|---|---|
| modulo trasplantado | `rust-core/src/key_admission.rs` |
| proyecto upstream | `ximatai/codexone` |
| licencia | MIT |
| destino en el daemon | `rust-core/src/api_key.rs` |
| fichero upstream | `rust/execution/src/admission.rs` (Key / KeyPolicy / KeyLimits / checked_key / authenticate) |
| sha256 del fichero upstream | `062d572145b7c51ebbf036b98a4cc79d1362f9659b781d89e6c5f38200578ef1` |
| fichero upstream | `rust/execution/src/model.rs` (valid_id / valid_model / check_time / MAX_AMOUNT) |
| sha256 del fichero upstream | `05ea7cbc45a8706514a5ce816b19895110520e23b8b60ef2e17cecc94eab567c` |

### Aviso de atribucion (MIT)

```
MIT License

Copyright (c) the authors of ximatai/codexone

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

### Modificaciones

* SQLite (rusqlite) fuera: aqui solo se comprueba la clave ya leida;
  el almacen es del llamante;
* ExecutionError del upstream -> ErrorClave con tres casos (AlmacenNoDisponible,
  NoAutorizada, Caducada) y su mensaje;
* Nullable<T> (que distingue null de ausente) se conserva como Anulable<T>.

---

## `crates/gates/src/aprobacion_estado.rs`

| campo | valor |
|---|---|
| modulo trasplantado | `crates/gates/src/aprobacion_estado.rs` |
| proyecto upstream | `ugurboz/openchef` |
| licencia | Apache-2.0 |
| destino en el daemon | `rust-core/src/gates.rs` |
| fichero upstream | `crates/openchef-core/src/approval.rs` (ApprovalKind / ApprovalStatus / Approval / Decision / APPROVAL_TIMEOUT) |
| sha256 del fichero upstream | `0d98c703f4e948acf8ae275a23a1f0bdb5f3de94e6c93d7b61a79529122c98d9` |

### Aviso de atribucion (Apache-2.0, apartado 4)

```
Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

    http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS, WITHOUT
WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied. See the
License for the specific language governing permissions and limitations under
the License.
```

El aviso de copyright del upstream va en el LICENSE de su repo; el
estado modificado se declara aqui (Apache-2.0, apartado 4.b).

### Modificaciones

* time::OffsetDateTime -> epoch en segundos (el daemon no depende de time);
* el macro string_enum! del upstream y su conversor a texto se reimplementan
  con as_str / from_str a mano;
* Error del upstream -> String con el motivo (este crate no tiene dependencias).

---

## `rust-core/src/quota_failover.rs`

| campo | valor |
|---|---|
| modulo trasplantado | `rust-core/src/quota_failover.rs` |
| proyecto upstream | `treeleaves30760/all-code` |
| licencia | MIT |
| destino en el daemon | `rust-core/src/llm_gateway.rs` |
| fichero upstream | `src/bridge/failover.rs` (is_quota_refusal / retry_hint / FallbackPlan) |
| sha256 del fichero upstream | `7f7929730a638943b055efbf261468e2bb7b5efeee3be32e8a189bb40cd3ff47` |

### Aviso de atribucion (MIT)

```
MIT License

Copyright (c) the authors of treeleaves30760/all-code

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

### Modificaciones

* http::StatusCode -> el estado numerico (u16) y HeaderMap -> un
  BTreeMap de cabeceras: este modulo no depende de ninguna libreria HTTP;
* Instant de tokio -> std::time::Instant;
* el cuerpo JSON se lee con serde_json (que el daemon ya tiene).

---

## `rust-core/src/mcp_grant.rs`

| campo | valor |
|---|---|
| modulo trasplantado | `rust-core/src/mcp_grant.rs` |
| proyecto upstream | `yyjeqhc/webcodex` |
| licencia | Apache-2.0 |
| destino en el daemon | `rust-core/src/mcp_server.rs` |
| fichero upstream | `apps/desktop/src-tauri/src/runner_capability_grant.rs` (GrantRequest / AuthorizationSnapshot / observe / read_user_token) |
| sha256 del fichero upstream | `47cfa7ac2b39334bdc1581edb18006f2e5b796adbf03af241a280526146c7dc8` |

### Aviso de atribucion (Apache-2.0, apartado 4)

```
Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

    http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS, WITHOUT
WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied. See the
License for the specific language governing permissions and limitations under
the License.
```

El aviso de copyright del upstream va en el LICENSE de su repo; el
estado modificado se declara aqui (Apache-2.0, apartado 4.b).

### Modificaciones

* sin cliente HTTP: aqui se validan la URL, el token, el cuerpo y el
  tamano de la respuesta; el transporte es del llamante;
* reqwest/url fuera: la URL se comprueba con un analizador propio;
* SettingsTarget del upstream -> esperado como texto (el destino es del daemon).

---

## `rust-core/src/secciones_doc.rs`

| campo | valor |
|---|---|
| modulo trasplantado | `rust-core/src/secciones_doc.rs` |
| proyecto upstream | `getployz/ployz` |
| licencia | Apache-2.0 |
| destino en el daemon | `rust-core/src/skills.rs` |
| fichero upstream | `core/crates/ployz-agent-tools/src/docs/split.rs` (Section / split / front / slug / plain / resolve_links) |
| sha256 del fichero upstream | `869a34010e71a76aba95beb0c3355c27fa0a618e8f73168f20c7c4ab2120e965` |

### Aviso de atribucion (Apache-2.0, apartado 4)

```
Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

    http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS, WITHOUT
WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied. See the
License for the specific language governing permissions and limitations under
the License.
```

El aviso de copyright del upstream va en el LICENSE de su repo; el
estado modificado se declara aqui (Apache-2.0, apartado 4.b).

### Modificaciones

* sin regex: el troceado y la reescritura de enlaces son scanners
  explicitos (este modulo no puede depender de nada);
* los &'static str del upstream son String aqui;
* los nombres van en espanol, como el resto del daemon.

---

## `rust-core/src/close_telemetry.rs`

| campo | valor |
|---|---|
| modulo trasplantado | `rust-core/src/close_telemetry.rs` |
| proyecto upstream | `Joey-Kot/Codex-Pass` |
| licencia | MIT |
| destino en el daemon | `rust-core/src/telemetria.rs` |
| fichero upstream | `src/proxy/audit.rs` (`Audit` / `terminal_outcome` / `observe_usage` / `accumulate_usage`) |
| sha256 del fichero upstream | `12a4bca1b34068f43338996d08b8cb5983ab5df9178b26a791ec5b64ef16a6bb` |

### Aviso de atribucion (MIT)

```
MIT License

Copyright (c) 2026 Codex-Pass contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

```

### Modificaciones

* sin axum, sin sqlite y sin chrono: aqui solo el veredicto, el uso y el reloj;
* `serde_json::Value` se queda (el daemon ya lo tiene) para leer el cuerpo de la respuesta;
* los nombres van en espanol;
* el upstream distingue el motivo de la cancelacion (la del upstream, la del cliente y la que llega con el evento terminal): aqui el veredicto es el mismo y el MOTIVO conserva de donde viene la cancelacion;
* el uso que no llega no se convierte en cero: se distinguen ausente, nulo, invalido y con valor.

## `rust-core/src/quota_window.rs`

| campo | valor |
|---|---|
| modulo trasplantado | `rust-core/src/quota_window.rs` |
| proyecto upstream | `avensolutions/ai-allowance` |
| licencia | MIT |
| destino en el daemon | `rust-core/src/telemetria.rs` |
| fichero upstream | `src/state.rs` (`QuotaWindow` / `remaining_percent` / `Pace` / `STALE_AFTER_SECS`) |
| sha256 del fichero upstream | `6c042a68f6fc5c8a202b9bf8d95300d8ba0618285d9d55a030b9dcd7d984359f` |

### Aviso de atribucion (MIT)

```
MIT License

Copyright (c) 2026 avensolutions.ai

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

```

### Modificaciones

* `chrono::DateTime<Utc>` -> epoch en segundos (`i64`): el daemon no depende del crate `chrono`;
* la app de bandeja del upstream se queda fuera: aqui no hay UI, hay el dato y su regla;
* el proveedor se identifica por su clave (`&str`) y no por un enum propio: el catalogo de proveedores vive en su propio modulo (`provider_kind.rs`);
* el TEXTO VISIBLE de la ventana sale en ingles (`75% left`, `checking reset`): el codigo y los comentarios van en espanol, el texto que ve el usuario va en ingles.

## `rust-core/src/provider_kind.rs`

| campo | valor |
|---|---|
| modulo trasplantado | `rust-core/src/provider_kind.rs` |
| proyecto upstream | `jeremychone/rust-genai` |
| licencia | MIT OR Apache-2.0 (se aplica la MIT) |
| destino en el daemon | `rust-core/src/provider_catalog.rs` |
| fichero upstream | `src/adapter/adapter_kind.rs` (`AdapterKind` / `adapter_kind_str_maps` / `from_model` / `from_model_namespace`) |
| sha256 del fichero upstream | `4dc7237346b0d57edf457c7c71d2114e49d66645bd270e822929af1449e89a0d` |

### Attribution notice (MIT, the one between the two offered by the upstream)

```
MIT License

Copyright (c) 2026 Jeremy Chone

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

```

El upstream es de licencia dual (MIT OR Apache-2.0: `LICENSE-MIT` y `LICENSE-APACHE` en la raiz). Aqui se aplica la MIT, que es la que menos exige; si mas adelante el codigo se distribuye bajo Apache-2.0, el aviso de Apache-2.0 esta en `LICENSE-APACHE` del upstream y la declaracion de modificacion es la de este documento (apartado 4.b).

### Modificaciones

* sin `derive_more` ni macro de enum: el mapa de textos y claves es una tabla `const` escrita a mano;
* `ModelName::split_as_namespace_and_name` -> un `split_once` propio;
* los ~40 adaptadores del upstream se reducen a los que el daemon conoce; los endpoints propios (`genai_1`, `genai_2`...) se conservan numerados;
* `Result<Self>` del upstream -> `Option<Self>` con un `RESPALDO` explicito (el proveedor local): un modelo que no se reconoce no se guarda como "desconocido";
* los nombres van en espanol.

## `rust-core/src/respuesta_cuota.rs`

| campo | valor |
|---|---|
| modulo trasplantado | `rust-core/src/respuesta_cuota.rs` |
| proyecto upstream | `avensolutions/ai-allowance` |
| licencia | MIT |
| destino en el daemon | `rust-core/src/quota_guard.rs` |
| fichero upstream | `src/providers/claude.rs` (`UsageData / RateLimits / parse_helper_output`) |
| sha256 del fichero upstream | `26995e9c61f8cae0a041e934a23316a418e5c645deffaf03cbcc9ca3b70cd6d4` |

### Aviso de atribucion (MIT)

```
MIT License

Copyright (c) 2026 avensolutions.ai

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

### Modificaciones

* `chrono` fuera: la marca ISO-8601 se convierte a epoch con aritmetica propia (el daemon no depende del crate `chrono`);
* `serde::Deserialize` fuera: la lectura es tolerante con `serde_json::Value` (el daemon ya lo tiene), asi que un campo nuevo del proveedor no rompe la lectura;
* la forma generica (`limits[]`, con `percent` y `scope.model.display_name`) y la tipada (`model_scoped`, con `utilization`) se leen como la misma magnitud con dos nombres;
* el identificador de la ventana es de Claude (el del upstream), pero el destino es `rust-core/src/quota_guard.rs`;
* los mensajes de error son TEXTO VISIBLE (acaban siendo el motivo de un rechazo) y van en INGLES; el codigo y los comentarios en espanol.

## Repos SIN permiso de copiar (se reimplementa, no se copia)

Los repos sin LICENSE en la raiz no tienen cesion de derechos: su codigo NO se
trasplanta. En sus dosieres la linea de puerto lleva el sufijo
`(reimplementar: no hay permiso de copiar)` y lo que se escribe en el daemon es una
implementacion nueva (200-400 lineas por idea) que usa la ruta y el simbolo del
upstream como ESPECIFICACION, no como fuente.

