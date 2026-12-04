//! `pc/adbio` — LA FRONTERA DE E/S CON EL MÓVIL.
//!
//! Por qué existe
//! -------------
//! En el sandbox **no hay móvil** (ADB bloqueado a nivel de `adbd`), así que
//! cualquier port del tooling del PC tiene que poder verificarse **sin
//! hardware**.  Por eso todo lo que habla con el teléfono pasa por el trait
//! [`Movil`], y hay tres implementaciones:
//!
//! * [`AdbServidor`] — el **servidor ADB** local (`127.0.0.1:5037`, o sea el
//!   `adb` de platform-tools que tiene el jefe en el PC).
//! * [`AdbDirecto`] — `adbd` **directo** por TCP (`<ip>:5555`).
//! * [`MovilFalso`] — el **doble de pruebas**: responde a un guion y graba
//!   las llamadas.
//!
//! MEASURED (2026-11-23): el cliente ADB nativo de [`crate::adb_client`] ya
//! habla el protocolo bien (magic = `comando ^ 0xFFFFFFFF`, CRC JAMCRC con
//! init 0 y **sin** XOR final) ⇒ aquí **no** se llama al binario `adb`
//! externo: se reutiliza ese cliente tal cual.
//!
//! El código de salida
//! -------------------
//! El protocolo `shell:` de ADB **no** devuelve el estado de salida del
//! comando (sólo stdout, con stderr mezclado dentro).  Los guiones del repo
//! lo suplían con `grep`, `|| echo NO` y `&&` a ojo.  Aquí se hace
//! explícito: cada comando se envuelve con un **marcador** que imprime el
//! `$?` real, y [`Salida::codigo`] lo recoge.
//!
//! MEASURED (2026-11-23): `adb shell` mete un `\r` al final de cada línea ⇒
//! todo se normaliza con [`super::quitar_cr`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{quitar_cr, ErrorPc, Resultado, BIN_MOVIL};
use crate::adb_client::{
    AdbServer, Adbd, Device, Message, CMD_CLSE, CMD_CNXN, CMD_OKAY, CMD_OPEN, CMD_WRTE, SYNC_DATA,
    SYNC_DONE, SYNC_FAIL, SYNC_OKAY, SYNC_RECV, SYNC_SEND,
};

/// Marca con la que el móvil imprime el código de salida real.
///
/// Es improbable que un comando la genere por casualidad (cadena larga y
/// específica), pero aun así se busca **la última** aparición.
pub const MARCA_RC: &str = "__MEGADAEMON_RC__=";

/// Tope por defecto de la salida de un comando (1 MiB, como `adb_client`).
pub const MAX_BYTES_SHELL: usize = 1024 * 1024;

/// Salida de un comando ejecutado en el móvil.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Salida {
    /// Código de salida real (`$?` del shell del móvil).  `0` = bien.
    pub codigo: i32,
    /// stdout (con stderr mezclado dentro: ADB los une).
    pub stdout: String,
}

impl Salida {
    /// ¿Terminó bien?
    pub fn ok(&self) -> bool {
        self.codigo == 0
    }

    /// La salida sin CR y sin líneas vacías al final.
    pub fn lineas(&self) -> Vec<String> {
        super::lineas_limpias(&self.stdout)
    }

    /// La primera línea no vacía.
    pub fn primera_linea(&self) -> Option<String> {
        self.lineas().into_iter().find(|l| !l.is_empty())
    }
}

/// La frontera con el móvil.
///
/// Todo el tooling del PC habla con el teléfono **sólo** a través de este
/// trait: así los tests pueden inyectar un doble y no hace falta hardware.
pub trait Movil {
    /// Ejecuta un comando **sin** root.
    fn shell(&mut self, cmd: &str) -> Resultado<Salida>;

    /// Ejecuta un comando **como root** (`su -mm -c`).
    ///
    /// El guion original usaba `su -mm -c '...'` con comillas a mano; aquí se
    /// usa [`crate::sync::shell_quote`] para que un comando con comillas no
    /// rompa la invocación.
    fn shell_root(&mut self, cmd: &str) -> Resultado<Salida> {
        let prefijo = self.prefijo_root();
        self.shell(&format!("{prefijo} {}", crate::sync::shell_quote(cmd)))
    }

    /// Sube un fichero al móvil.  Devuelve los bytes enviados.
    fn push(&mut self, local: &Path, remoto: &str) -> Resultado<u64>;

    /// Baja un fichero del móvil.  Devuelve los bytes recibidos.
    fn pull(&mut self, remoto: &str, local: &Path) -> Resultado<u64>;

    /// Cómo se pide root en este dispositivo (`su -mm -c` por defecto).
    fn prefijo_root(&self) -> &str {
        "su -mm -c"
    }

    /// Nombre del dispositivo (para los informes).
    fn nombre(&self) -> String {
        "movil".to_string()
    }

    /// ¿Existe la ruta en el móvil?
    fn existe(&mut self, ruta: &str) -> bool {
        let cmd = format!(
            "test -e {} && echo SI || echo NO",
            crate::sync::shell_quote(ruta)
        );
        match self.shell(&cmd) {
            Ok(s) => s.stdout.contains("SI"),
            Err(_) => false,
        }
    }

    /// Contenido de un fichero del móvil (`None` si no existe o no se puede).
    fn leer(&mut self, ruta: &str) -> Option<String> {
        let cmd = format!("cat {}", crate::sync::shell_quote(ruta));
        match self.shell(&cmd) {
            Ok(s) if s.ok() => Some(s.stdout),
            _ => None,
        }
    }

    /// Contenido **binario** de un fichero del móvil (bytes exactos).
    ///
    /// El `cat` del shell no vale: el protocolo `shell:` de ADB no es
    /// binario-safe (el shell mete `\r` y puede truncar).  Por eso se usa el
    /// servicio `sync:` (el mismo de `adb pull`), que sí lo es.
    fn leer_binario(&mut self, ruta: &str) -> Option<Vec<u8>> {
        // Temporal EXCLUSIVO: nada de seguir un symlink en `/tmp`.
        let dir = super::dir_temporal_exclusivo("md-f5-leer").ok()?;
        let local = dir.join("lectura.bin");
        let r = self.pull(ruta, &local);
        let datos = r.ok().and_then(|_| std::fs::read(&local).ok());
        super::limpiar_temporal(&dir);
        datos
    }

    /// Nombres de las entradas de un directorio del móvil.
    fn listar(&mut self, dir: &str) -> Vec<String> {
        let cmd = format!("ls -1 {}", crate::sync::shell_quote(dir));
        match self.shell(&cmd) {
            Ok(s) => s.lineas().into_iter().filter(|l| !l.is_empty()).collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Código HTTP de una URL **desde el móvil**.
    ///
    /// MEASURED (2026-11-21, S21 con Android 14): el móvil **no tiene `curl`**
    /// (`toybox wget` tampoco sirve) ⇒ el sondeo fiable es el propio binario
    /// del daemon (`megadaemon-core probe <url>` imprime el código HTTP en
    /// stdout).  Ése es el primer camino; `curl` y `toybox wget` son el
    /// respaldo.
    fn http_code(&mut self, url: &str) -> u16 {
        // 1) El binario del daemon (siempre instalado si el móvil funciona).
        let cmd = format!(
            "{BIN_MOVIL} probe {} 2>/dev/null",
            crate::sync::shell_quote(url)
        );
        if let Ok(s) = self.shell(&cmd) {
            if let Some(c) = s.primera_linea() {
                if let Some(n) = c
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse::<u16>()
                    .ok()
                {
                    if n > 0 {
                        return n;
                    }
                }
            }
        }
        // 2) `curl` (si estuviera).
        let cmd = format!(
            "curl -s -m 5 -o /dev/null -w '%{{http_code}}' {}",
            crate::sync::shell_quote(url)
        );
        if let Ok(s) = self.shell(&cmd) {
            if let Some(c) = s.primera_linea() {
                if let Ok(n) = c.trim().parse::<u16>() {
                    if n > 0 {
                        return n;
                    }
                }
            }
        }
        // 3) `toybox wget`: sólo distingue 200 de "no responde".
        let cmd = format!(
            "toybox wget -q -O /dev/null {} && echo 200 || echo 000",
            crate::sync::shell_quote(url)
        );
        if let Ok(s) = self.shell(&cmd) {
            if s.stdout.contains("200") {
                return 200;
            }
        }
        0
    }
}

/// Envuelve un comando para que imprima su código de salida real.
pub fn envolver_con_rc(cmd: &str) -> String {
    // `printf '__MEGADAEMON_RC__=%s\n' "$?"` (el `\n` literal lo pone el shell).
    format!("{cmd}; printf '") + MARCA_RC + "%s\\n' \"$?\""
}

/// Extrae el código de salida del marcador de una salida.
pub fn extraer_rc(salida: &str) -> Option<i32> {
    let mut encontrado = None;
    for l in quitar_cr(salida).lines() {
        if let Some(rest) = l.strip_prefix(MARCA_RC) {
            if let Ok(n) = rest.trim().parse::<i32>() {
                encontrado = Some(n);
            }
        }
    }
    encontrado
}

/// Separa la salida real del marcador (y deja el código de salida).
pub fn partir_salida(salida: &str) -> (i32, String) {
    let codigo = extraer_rc(salida).unwrap_or(0);
    let limpio = quitar_cr(salida)
        .lines()
        .filter(|l| !l.starts_with(MARCA_RC))
        .collect::<Vec<_>>()
        .join("\n");
    (codigo, limpio)
}

// ========================================================================= //
// Transporte 1: el SERVIDOR ADB local (el `adb` de platform-tools)
// ========================================================================= //

/// Habla con el móvil a través del **servidor ADB** local.
///
/// MEASURED: [`crate::adb_client::AdbServer`] sólo implementa `devices()` y
/// `shell()` ⇒ la **subida** se hace aquí, con el servicio `sync:` del
/// protocolo ADB (`host:transport:<serie>:sync:`), que es lo que hace
/// `adb push` por debajo.
pub struct AdbServidor {
    server: AdbServer,
    serial: String,
    addr: String,
    timeout: Duration,
    max_bytes: usize,
}

impl AdbServidor {
    /// Conecta con el servidor ADB de `addr` (`127.0.0.1:5037` por defecto).
    pub fn nuevo(addr: &str, serial: &str, timeout: Duration) -> AdbServidor {
        AdbServidor {
            server: AdbServer::new(addr, timeout),
            serial: serial.to_string(),
            addr: addr.to_string(),
            timeout,
            max_bytes: MAX_BYTES_SHELL,
        }
    }

    /// Lista los dispositivos que ve el servidor ADB.
    pub fn dispositivos(&self) -> Resultado<Vec<Device>> {
        Ok(self.server.devices()?)
    }

    /// ¿El serie parece un `host:puerto` (ADB por TCP)?
    fn es_tcp(&self) -> bool {
        self.serial.contains(':')
    }

    fn host_puerto(&self) -> Option<(&str, u16)> {
        let (h, p) = self.serial.rsplit_once(':')?;
        Some((h, p.parse().ok()?))
    }
}

impl Movil for AdbServidor {
    fn shell(&mut self, cmd: &str) -> Resultado<Salida> {
        let envuelto = envolver_con_rc(cmd);
        let salida = self.server.shell(&self.serial, &envuelto, self.max_bytes)?;
        let (codigo, limpio) = partir_salida(&salida.output);
        Ok(Salida {
            codigo,
            stdout: limpio,
        })
    }

    fn push(&mut self, local: &Path, remoto: &str) -> Resultado<u64> {
        let datos = std::fs::read(local)
            .map_err(|e| ErrorPc::Io(format!("no se pudo leer {}: {e}", local.display())))?;
        // Si el serie es `host:puerto`, el transporte DIRECTO (`adbd`) ya sabe
        // hacer push (servicio `sync:`) ⇒ se usa ese camino, más simple.
        if self.es_tcp() {
            if let Some((h, p)) = self.host_puerto() {
                let adbd = Adbd::new(h, p, self.timeout);
                let n = adbd.push_file(remoto, &datos)?;
                return Ok(n as u64);
            }
        }
        let n = push_por_servidor(&self.addr, &self.serial, remoto, &datos, self.timeout)?;
        Ok(n as u64)
    }

    fn pull(&mut self, remoto: &str, local: &Path) -> Resultado<u64> {
        if self.es_tcp() {
            if let Some((h, p)) = self.host_puerto() {
                let adbd = Adbd::new(h, p, self.timeout);
                let datos = adbd.pull_file(remoto, self.max_bytes)?;
                std::fs::write(local, &datos).map_err(|e| {
                    ErrorPc::Io(format!("no se pudo escribir {}: {e}", local.display()))
                })?;
                return Ok(datos.len() as u64);
            }
        }
        let datos = pull_por_servidor(
            &self.addr,
            &self.serial,
            remoto,
            self.max_bytes,
            self.timeout,
        )?;
        std::fs::write(local, &datos)
            .map_err(|e| ErrorPc::Io(format!("no se pudo escribir {}: {e}", local.display())))?;
        Ok(datos.len() as u64)
    }

    fn nombre(&self) -> String {
        format!("adb:{}/{}", self.addr, self.serial)
    }
}

impl AdbServidor {
    /// Dirección del servidor ADB (para los informes).
    pub fn server_addr(&self) -> &str {
        &self.addr
    }
}

/// Sube un fichero con el servicio `sync:` a través del servidor ADB.
///
/// Equivalente nativo de `adb push`: `SEND <ruta>` → bloques `DATA` → `DONE`.
fn push_por_servidor(
    addr: &str,
    serial: &str,
    remoto: &str,
    datos: &[u8],
    timeout: Duration,
) -> Resultado<usize> {
    let mut c = crate::adb_client::AdbClient::connect(addr, timeout)?;
    let res = (|| -> Resultado<usize> {
        c.send(&Message::new(
            CMD_CNXN,
            crate::adb_client::ADB_VERSION,
            crate::adb_client::MAX_PAYLOAD,
            Vec::new(),
        ))?;
        let peticion = format!("host:transport:{serial}:sync:");
        c.send(&Message::new(CMD_OPEN, 1, 0, peticion.into_bytes()))?;
        // El servidor responde OKAY al OPEN.
        let mut abierto = false;
        loop {
            let m = c.recv()?;
            match m.command {
                CMD_OKAY if m.arg0 == 1 => {
                    abierto = true;
                    break;
                }
                CMD_CLSE => break,
                _ => {}
            }
        }
        if !abierto {
            return Err(ErrorPc::Adb(
                "el servidor ADB no abrió el stream sync (push). \
                 ¿El móvil está en estado 'device'?"
                    .into(),
            ));
        }
        // SEND <ruta>\0
        let mut req = Vec::with_capacity(remoto.len() + 5);
        req.extend_from_slice(&SYNC_SEND.to_le_bytes());
        req.extend_from_slice(remoto.as_bytes());
        req.push(0);
        c.send(&Message::new(CMD_WRTE, 1, 0, req))?;
        // Bloques DATA
        let mut enviados = 0usize;
        for bloque in datos.chunks(crate::adb_client::SYNC_CHUNK) {
            let mut blk = Vec::with_capacity(8 + bloque.len());
            blk.extend_from_slice(&SYNC_DATA.to_le_bytes());
            blk.extend_from_slice(&(bloque.len() as u32).to_le_bytes());
            blk.extend_from_slice(bloque);
            c.send(&Message::new(CMD_WRTE, 1, 0, blk))?;
            enviados += bloque.len();
        }
        // DONE + mtime (0 = ahora)
        let mut done = Vec::with_capacity(8);
        done.extend_from_slice(&SYNC_DONE.to_le_bytes());
        done.extend_from_slice(&0u32.to_le_bytes());
        c.send(&Message::new(CMD_WRTE, 1, 0, done))?;
        // Respuesta: OKAY o FAIL.
        let (id, payload) = leer_paquete_sync(&mut c)?;
        match id {
            SYNC_OKAY => Ok(enviados),
            SYNC_FAIL => Err(ErrorPc::Adb(format!(
                "el dispositivo rechazó la subida de {remoto}: {}",
                String::from_utf8_lossy(&payload)
            ))),
            other => Err(ErrorPc::Adb(format!(
                "respuesta inesperada al push: id={other:#x}"
            ))),
        }
    })();
    c.close();
    res
}

/// Baja un fichero con el servicio `sync:` a través del servidor ADB.
fn pull_por_servidor(
    addr: &str,
    serial: &str,
    remoto: &str,
    max_bytes: usize,
    timeout: Duration,
) -> Resultado<Vec<u8>> {
    let mut c = crate::adb_client::AdbClient::connect(addr, timeout)?;
    let res = (|| -> Resultado<Vec<u8>> {
        c.send(&Message::new(
            CMD_CNXN,
            crate::adb_client::ADB_VERSION,
            crate::adb_client::MAX_PAYLOAD,
            Vec::new(),
        ))?;
        let peticion = format!("host:transport:{serial}:sync:");
        c.send(&Message::new(CMD_OPEN, 1, 0, peticion.into_bytes()))?;
        let mut abierto = false;
        loop {
            let m = c.recv()?;
            match m.command {
                CMD_OKAY if m.arg0 == 1 => {
                    abierto = true;
                    break;
                }
                CMD_CLSE => break,
                _ => {}
            }
        }
        if !abierto {
            return Err(ErrorPc::Adb(
                "el servidor ADB no abrió el stream sync (pull). \
                 ¿El móvil está en estado 'device'?"
                    .into(),
            ));
        }
        let mut req = Vec::with_capacity(remoto.len() + 5);
        req.extend_from_slice(&SYNC_RECV.to_le_bytes());
        req.extend_from_slice(remoto.as_bytes());
        req.push(0);
        c.send(&Message::new(CMD_WRTE, 1, 0, req))?;
        let mut salida: Vec<u8> = Vec::new();
        loop {
            let (id, payload) = leer_paquete_sync(&mut c)?;
            match id {
                SYNC_DATA => {
                    if salida.len() + payload.len() > max_bytes {
                        let hueco = max_bytes.saturating_sub(salida.len());
                        salida.extend_from_slice(&payload[..hueco.min(payload.len())]);
                        break;
                    }
                    salida.extend_from_slice(&payload);
                }
                SYNC_DONE => break,
                SYNC_FAIL => {
                    return Err(ErrorPc::Adb(format!(
                        "el dispositivo no pudo leer {remoto}: {}",
                        String::from_utf8_lossy(&payload)
                    )))
                }
                SYNC_OKAY => continue,
                other => {
                    return Err(ErrorPc::Adb(format!(
                        "respuesta inesperada al pull: id={other:#x}"
                    )))
                }
            }
        }
        Ok(salida)
    })();
    c.close();
    res
}

/// Lee el siguiente paquete del protocolo `sync:` (4 bytes de id + payload).
fn leer_paquete_sync(c: &mut crate::adb_client::AdbClient) -> Resultado<(u32, Vec<u8>)> {
    let mut buf: Vec<u8> = Vec::new();
    loop {
        if buf.len() >= 4 {
            let id = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
            match id {
                SYNC_DATA => {
                    if buf.len() >= 8 {
                        let len = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]) as usize;
                        if buf.len() >= 8 + len {
                            let payload = buf[8..8 + len].to_vec();
                            buf.drain(..8 + len);
                            return Ok((id, payload));
                        }
                    }
                }
                SYNC_DONE => {
                    if buf.len() >= 8 {
                        buf.drain(..8);
                        return Ok((id, Vec::new()));
                    }
                }
                SYNC_OKAY => {
                    buf.drain(..4);
                    return Ok((id, Vec::new()));
                }
                SYNC_FAIL => {
                    if buf.len() >= 8 {
                        let len = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]) as usize;
                        if buf.len() >= 8 + len {
                            let payload = buf[8..8 + len].to_vec();
                            buf.drain(..8 + len);
                            return Ok((id, payload));
                        }
                    }
                }
                other => {
                    return Err(ErrorPc::Adb(format!(
                        "paquete sync desconocido: id={other:#x}"
                    )));
                }
            }
        }
        let m = c.recv()?;
        match m.command {
            CMD_WRTE => buf.extend_from_slice(&m.payload),
            CMD_OKAY => continue,
            CMD_CLSE => {
                return Err(ErrorPc::Adb("el dispositivo cerró el stream sync".into()));
            }
            _ => continue,
        }
    }
}

// ========================================================================= //
// Transporte 2: `adbd` DIRECTO por TCP
// ========================================================================= //

/// Habla con `adbd` **directo** por TCP (`<ip>:5555`).
///
/// Es el mismo cliente nativo de [`crate::adb_client::Adbd`] que usa el
/// daemon en el móvil: shell, push y pull.
pub struct AdbDirecto {
    adbd: Adbd,
    max_bytes: usize,
    addr: String,
}

impl AdbDirecto {
    /// Apunta al `adbd` de `host:puerto`.
    pub fn nuevo(host: &str, puerto: u16, timeout: Duration) -> AdbDirecto {
        AdbDirecto {
            adbd: Adbd::new(host, puerto, timeout),
            max_bytes: MAX_BYTES_SHELL,
            addr: format!("{host}:{puerto}"),
        }
    }

    /// Banner del `adbd` (modelo, versión...).
    pub fn banner(&self) -> Resultado<String> {
        Ok(self.adbd.banner()?)
    }
}

impl Movil for AdbDirecto {
    fn shell(&mut self, cmd: &str) -> Resultado<Salida> {
        let envuelto = envolver_con_rc(cmd);
        let salida = self.adbd.shell(&envuelto, self.max_bytes)?;
        let (codigo, limpio) = partir_salida(&salida.output);
        Ok(Salida {
            codigo,
            stdout: limpio,
        })
    }

    fn push(&mut self, local: &Path, remoto: &str) -> Resultado<u64> {
        let datos = std::fs::read(local)
            .map_err(|e| ErrorPc::Io(format!("no se pudo leer {}: {e}", local.display())))?;
        let n = self.adbd.push_file(remoto, &datos)?;
        Ok(n as u64)
    }

    fn pull(&mut self, remoto: &str, local: &Path) -> Resultado<u64> {
        let datos = self.adbd.pull_file(remoto, self.max_bytes)?;
        std::fs::write(local, &datos)
            .map_err(|e| ErrorPc::Io(format!("no se pudo escribir {}: {e}", local.display())))?;
        Ok(datos.len() as u64)
    }

    fn nombre(&self) -> String {
        format!("adbd:{}", self.addr)
    }
}

// ========================================================================= //
// El DOBLE DE PRUEBAS
// ========================================================================= //

/// Una regla del guion del móvil falso: si el comando **empieza** por
/// `prefijo`, se responde con `codigo` y `salida`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Regla {
    /// Prefijo del comando.
    pub prefijo: String,
    /// Código de salida.
    pub codigo: i32,
    /// Salida del comando.
    pub salida: String,
}

/// Un móvil de mentira: responde a un guion y **graba** lo que se le pide.
///
/// Es lo que permite verificar el 100 % del tooling del PC sin hardware
/// (y sin el `adb` de platform-tools instalado).
#[derive(Debug, Clone)]
pub struct MovilFalso {
    reglas: Vec<Regla>,
    defecto: Regla,
    /// Llamadas registradas, en orden.
    pub llamadas: Vec<String>,
    /// Ficheros "subidos": (ruta remota, contenido).
    pub subidos: Vec<(String, Vec<u8>)>,
    /// Ficheros que "existen" en el móvil falso.
    pub ficheros: BTreeMap<String, String>,
    /// Ficheros **binarios** del móvil falso (bytes exactos).
    ///
    /// MEASURED (2026-12-01): el `cscfeature.xml` del CSC es un fichero OMC
    /// (gzip con sal y rotaciones) ⇒ NO es texto: si se guardaba en
    /// [`Self::ficheros`] (un `String`), los bytes se estropeaban al pasar
    /// por `String::from_utf8_lossy` y el parche nunca se podía verificar.
    pub ficheros_bin: BTreeMap<String, Vec<u8>>,
    /// Módulos instalados (para el CSC y el inventario).
    pub modulos: Vec<String>,
    /// Código HTTP que devuelve [`Movil::http_code`] (por URL).
    pub http: BTreeMap<String, u16>,
}

impl Default for MovilFalso {
    fn default() -> Self {
        MovilFalso::nuevo()
    }
}

impl MovilFalso {
    /// Móvil falso vacío (todo comando responde con salida vacía y código 0).
    pub fn nuevo() -> MovilFalso {
        MovilFalso {
            reglas: Vec::new(),
            defecto: Regla {
                prefijo: String::new(),
                codigo: 0,
                salida: String::new(),
            },
            llamadas: Vec::new(),
            subidos: Vec::new(),
            ficheros: BTreeMap::new(),
            ficheros_bin: BTreeMap::new(),
            modulos: Vec::new(),
            http: BTreeMap::new(),
        }
    }

    /// Añade una regla: si el comando empieza por `prefijo`, responde así.
    pub fn responde(mut self, prefijo: &str, salida: &str) -> MovilFalso {
        self.reglas.push(Regla {
            prefijo: prefijo.to_string(),
            codigo: 0,
            salida: salida.to_string(),
        });
        self
    }

    /// Añade una regla **con código de salida**.
    pub fn responde_con(mut self, prefijo: &str, codigo: i32, salida: &str) -> MovilFalso {
        self.reglas.push(Regla {
            prefijo: prefijo.to_string(),
            codigo,
            salida: salida.to_string(),
        });
        self
    }

    /// Respuesta por defecto (si ninguna regla encaja).
    pub fn por_defecto(mut self, salida: &str) -> MovilFalso {
        self.defecto.salida = salida.to_string();
        self
    }

    /// Declara que un fichero existe en el móvil falso.
    pub fn con_fichero(mut self, ruta: &str, contenido: &str) -> MovilFalso {
        self.ficheros
            .insert(ruta.to_string(), contenido.to_string());
        self
    }

    /// Un fichero **binario** en el móvil falso (bytes exactos).
    ///
    /// MEASURED (2026-12-01): el mock guardaba los ficheros como texto, así
    /// que un fichero binario (el OMC del CSC) llegaba corrupto al móvil
    /// falso y el parche no se podía verificar.
    pub fn con_fichero_bytes(mut self, ruta: &str, contenido: &[u8]) -> MovilFalso {
        self.ficheros_bin
            .insert(ruta.to_string(), contenido.to_vec());
        self
    }

    /// Declara un módulo instalado.
    pub fn con_modulo(mut self, nombre: &str) -> MovilFalso {
        self.modulos.push(nombre.to_string());
        self
    }

    /// Declara el código HTTP que devuelve el sondeo para una URL.
    pub fn con_http(mut self, url: &str, codigo: u16) -> MovilFalso {
        self.http.insert(url.to_string(), codigo);
        self
    }

    /// Las llamadas registradas (en orden).
    pub fn llamadas(&self) -> &[String] {
        &self.llamadas
    }

    /// ¿Se chamou a algo que contenga `aguja`?
    pub fn llamo(&self, aguja: &str) -> bool {
        self.llamadas.iter().any(|c| c.contains(aguja))
    }

    /// ¿Se subió el fichero `remoto`?
    pub fn subio(&self, remoto: &str) -> Option<&[u8]> {
        self.subidos
            .iter()
            .find(|(r, _)| r == remoto)
            .map(|(_, d)| d.as_slice())
    }

    fn buscar(&self, cmd: &str) -> &Regla {
        // La PRIMERA regla que encaja gana (orden de definición).
        for r in &self.reglas {
            if cmd.starts_with(&r.prefijo) {
                return r;
            }
        }
        &self.defecto
    }
}

impl Movil for MovilFalso {
    fn shell(&mut self, cmd: &str) -> Resultado<Salida> {
        self.llamadas.push(cmd.to_string());
        let r = self.buscar(cmd);
        Ok(Salida {
            codigo: r.codigo,
            stdout: r.salida.clone(),
        })
    }

    fn shell_root(&mut self, cmd: &str) -> Resultado<Salida> {
        // Se registra como root para poder distinguirlo del shell normal.
        self.llamadas.push(format!("ROOT {cmd}"));
        let r = self.buscar(cmd);
        Ok(Salida {
            codigo: r.codigo,
            stdout: r.salida.clone(),
        })
    }

    fn push(&mut self, local: &Path, remoto: &str) -> Resultado<u64> {
        let datos = std::fs::read(local)
            .map_err(|e| ErrorPc::Io(format!("no se pudo leer {}: {e}", local.display())))?;
        self.llamadas
            .push(format!("PUSH {} -> {remoto}", local.display()));
        self.subidos.push((remoto.to_string(), datos.clone()));
        Ok(datos.len() as u64)
    }

    fn pull(&mut self, remoto: &str, local: &Path) -> Resultado<u64> {
        let datos = self.ficheros.get(remoto).cloned().unwrap_or_default();
        self.llamadas
            .push(format!("PULL {remoto} -> {}", local.display()));
        std::fs::write(local, datos.as_bytes())
            .map_err(|e| ErrorPc::Io(format!("no se pudo escribir {}: {e}", local.display())))?;
        Ok(datos.len() as u64)
    }

    fn existe(&mut self, ruta: &str) -> bool {
        self.llamadas.push(format!("EXISTE {ruta}"));
        self.ficheros.contains_key(ruta)
    }

    fn leer(&mut self, ruta: &str) -> Option<String> {
        self.llamadas.push(format!("LEER {ruta}"));
        self.ficheros.get(ruta).cloned()
    }

    fn leer_binario(&mut self, ruta: &str) -> Option<Vec<u8>> {
        self.llamadas.push(format!("LEER-BIN {ruta}"));
        if let Some(b) = self.ficheros_bin.get(ruta) {
            return Some(b.clone());
        }
        self.ficheros.get(ruta).map(|s| s.as_bytes().to_vec())
    }

    fn listar(&mut self, dir: &str) -> Vec<String> {
        self.llamadas.push(format!("LISTAR {dir}"));
        let prefijo = format!("{dir}/");
        self.ficheros
            .keys()
            .filter_map(|k| k.strip_prefix(&prefijo))
            .filter(|k| !k.contains('/'))
            .map(|k| k.to_string())
            .collect()
    }

    fn http_code(&mut self, url: &str) -> u16 {
        self.llamadas.push(format!("HTTP {url}"));
        self.http.get(url).copied().unwrap_or(0)
    }

    fn nombre(&self) -> String {
        "movil-falso".to_string()
    }
}

/// Atajo: construye el móvil falso con una serie de reglas.
pub fn falso() -> MovilFalso {
    MovilFalso::nuevo()
}

/// Ruta local de un fichero temporal (para los pushes de prueba).
pub fn temporal(dir: &Path, nombre: &str) -> PathBuf {
    dir.join(nombre)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_marcador_Envuelve_y_se_parte() {
        let envuelto = envolver_con_rc("ls -1 /data");
        assert!(envuelto.starts_with("ls -1 /data;"));
        assert!(envuelto.contains(MARCA_RC));
        let salida = "a\nb\n__MEGADAEMON_RC__=7\n";
        let (codigo, limpio) = partir_salida(salida);
        assert_eq!(codigo, 7);
        assert_eq!(limpio, "a\nb");
    }

    #[test]
    fn el_codigo_de_salida_se_lee_siempre() {
        // Sin marcador (p. ej. si el comando se trunca) => 0, no un pánico.
        assert_eq!(partir_salida("hola").0, 0);
        assert_eq!(partir_salida("hola").1, "hola");
    }

    #[test]
    fn se_usa_el_ultimo_marcador() {
        let salida = format!("{MARCA_RC}1\nhola\n{MARCA_RC}5\n");
        assert_eq!(extraer_rc(&salida), Some(5));
    }

    #[test]
    fn el_movil_falso_responde_por_prefijo_y_graba_las_llamadas() {
        let mut m = MovilFalso::nuevo()
            .responde("getprop ro.product.model", "SM-G998B")
            .responde_con("ls /data", 2, "no existe");
        let s = m.shell("getprop ro.product.model").expect("shell");
        assert_eq!(s.stdout.trim(), "SM-G998B");
        assert!(s.ok());
        let s = m.shell("ls /data").expect("shell");
        assert_eq!(s.codigo, 2);
        assert!(!s.ok());
        assert!(m.llamo("getprop"));
        assert_eq!(m.llamadas().len(), 2);
    }

    #[test]
    fn el_movil_falso_registra_el_root_y_las_subidas() {
        let mut m = MovilFalso::nuevo();
        let dir = std::env::temp_dir().join(format!("md-f5-adbio-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let f = dir.join("x.sh");
        std::fs::write(&f, "hola").expect("write");
        m.push(&f, "/data/local/tmp/x.sh").expect("push");
        assert!(m.llamadas().iter().any(|c| c.starts_with("PUSH")));
        assert_eq!(m.subio("/data/local/tmp/x.sh"), Some(&b"hola"[..]));
        m.shell_root("id -u").expect("root");
        assert!(m.llamadas().iter().any(|c| c.starts_with("ROOT")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_movil_falso_sabe_que_ficheros_existen() {
        let mut m =
            MovilFalso::nuevo().con_fichero("/data/local/tmp/megadaemon/megadaemon-core", "ELF");
        assert!(m.existe("/data/local/tmp/megadaemon/megadaemon-core"));
        assert!(!m.existe("/data/local/tmp/megadaemon/no-existe"));
    }
}
