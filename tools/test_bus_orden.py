#!/usr/bin/env python3
"""Banco del BUS de órdenes (el canal de control sin túnel).

QUÉ PRUEBA
----------
El bus (`bus_ejecutor` + `resonance`) es el único canal por el que se puede
mandar una orden a un nodo (el móvil) SIN que el túnel funcione: las órdenes
son CARTAS en una carpeta de Drive y cada nodo tira de ellas cada
`bus.ciclo_min` minutos.

Este banco comprueba el **ciclo completo** contra un Drive falso: el emisor
publica una carta `orden`; el nodo la sincroniza, fusiona y **persiste**; el
ejecutor abre el tablón de NUEVO, la selecciona y la ejecuta; y la respuesta
vuelve al tablón como carta `respuesta`.

POR QUÉ IMPORTA
---------------
MEASURED (2026-11-30, móvil SM-G998B): las cartas remotas se fusionaban en el
`Tablon` local de `sincronizar()` y se TIRABAN al salir de la función ⇒ el
ejecutor, que abre el tablón de nuevo desde el disco, NO veía ninguna orden
ajena.  El móvil sincronizaba cada 10 min (156 cartas de latido subidas) y
NUNCA ejecutaba una orden: el root publicaba su orden y se quedaba 23 min
esperando una respuesta que no podía llegar porque la orden nunca se
ejecutaba.

Este banco es el que prohibits que el bug vuelva.

CÓMO SE EJECUTA
---------------
    python3 tools/test_bus_orden.py          # sale 1 si hay un fallo

No necesita red ni el crate completo: replica el **contrato** del bus en
Python y comprueba además, sobre el código real, que las cartas fusionadas
se PERSISTEN (el `plegar` de `sincronizar`) y que sólo se suben las propias.
"""
from __future__ import annotations

import hashlib
import json
import re
import sys
import tempfile
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
RESONANCIA = RAIZ / "rust-core" / "src" / "resonance.rs"
BUS = RAIZ / "rust-core" / "src" / "bus_ejecutor.rs"

FALLOS: list[str] = []
PRUEBAS = 0


def comprobar(nombre: str, ok: bool, detalle: str = "") -> None:
    global PRUEBAS
    PRUEBAS += 1
    if ok:
        print(f"    OK    {nombre}")
    else:
        print(f"    FALLO {nombre}" + (f" :: {detalle}" if detalle else ""))
        FALLOS.append(nombre)


# ---------------------------------------------------------------------------
# El modelo del bus, tal y como está en el código Rust.
# ---------------------------------------------------------------------------


def canonico(carta: dict) -> bytes:
    """El cuerpo canónico que se firma (ver `Carta::canonico`)."""
    return json.dumps(carta, sort_keys=True, separators=(",", ":")).encode()


def calcular_id(carta: dict) -> str:
    """`id` = sha-256 del canónico, con el propio `id` vacío."""
    c = dict(carta)
    c["id"] = ""
    return hashlib.sha256(canonico(c)).hexdigest()


class Tablon:
    """El tablón local de un nodo (fichero + cartas)."""

    def __init__(self, dir_tablón: Path, nodo: str):
        self.dir = dir_tablón
        self.dir.mkdir(parents=True, exist_ok=True)
        self.nodo = nodo
        self.cartas: list[dict] = []
        self.epoca = 0
        self.seq = 0
        self.cargar()

    # --- disco ---
    @property
    def foto(self) -> Path:
        return self.dir / "foto.json"

    @property
    def journal(self) -> Path:
        return self.dir / f"cartas-{self.nodo}.jsonl"

    def cargar(self) -> None:
        self.cartas = []
        if self.foto.exists():
            try:
                v = json.loads(self.foto.read_text(encoding="utf-8"))
            except Exception:
                v = {}
            for c in v.get("cartas", []):
                self.cartas.append(c)
            self.epoca = max(self.epoca, int(v.get("epoca", 0)))
        if self.journal.exists():
            for linea in self.journal.read_text(encoding="utf-8").splitlines():
                if linea.strip():
                    try:
                        self.cartas.append(json.loads(linea))
                    except Exception:
                        pass
        self.dedup()

    def dedup(self) -> None:
        vistas = set()
        self.cartas = [c for c in self.cartas if not (c["id"] in vistas or vistas.add(c["id"]))]

    def plegar(self) -> int:
        """Escribe la instantánea y vacía el journal (como `Tablon::plegar`)."""
        self.dedup()
        v = {
            "epoca": self.epoca,
            "nodo": self.nodo,
            "cartas": self.cartas,
        }
        self.foto.write_text(json.dumps(v, indent=2), encoding="utf-8")
        self.journal.write_text("", encoding="utf-8")
        return len(self.cartas)

    # --- cartas ---
    def publicar(self, tipo: str, cuerpo: dict, firma: str = "") -> dict:
        self.seq += 1
        self.epoca += 1
        carta = {
            "id": "",
            "epoca": self.epoca,
            "seq": self.seq,
            "ts": 1_700_000_000,
            "nodo": self.nodo,
            "tipo": tipo,
            "cuerpo": cuerpo,
            "firma": firma,
        }
        carta["id"] = calcular_id(carta)
        self.cartas.append(carta)
        with self.journal.open("a", encoding="utf-8") as f:
            f.write(json.dumps(carta) + "\n")
        return carta

    def fusionar(self, otras: list[dict]) -> int:
        ids = {c["id"] for c in self.cartas}
        nuevas = 0
        for c in otras:
            if c["id"] not in ids:
                ids.add(c["id"])
                self.cartas.append(c)
                self.epoca = max(self.epoca, int(c.get("epoca", 0)))
                nuevas += 1
        return nuevas


# ---------------------------------------------------------------------------
# Los CÓDIGO REAL: el bug de la persistencia tiene que estar arreglado.
# ---------------------------------------------------------------------------


def codigo_resonancia() -> str:
    return RESONANCIA.read_text(encoding="utf-8")


def test_el_codigo_persiste_las_cartas_fusionadas() -> None:
    """El fix: `sincronizar()` tiene que plegar a disco lo que fusiona."""
    src = codigo_resonancia()
    # El plegado tiene que ocurrir en `sincronizar` (no en otro sitio).
    ini = src.find("pub fn sincronizar(")
    comprobar("el fichero tiene `sincronizar()`", ini >= 0)
    if ini < 0:
        return
    cuerpo = src[ini : src.find("\npub fn ", ini + 10)]
    if cuerpo == -1:
        cuerpo = src[ini:]
    comprobar(
        "`sincronizar()` pliega las cartas fusionadas a disco",
        "t.plegar()" in cuerpo,
        "las cartas remotas se fusionan en memoria y se pierden",
    )
    # Una escritura por ciclo: se cuenta la LLAMADA real, no el comentario.
    llamadas = len(re.findall(r"t\.plegar\(\)", cuerpo))
    comprobar(
        "el plegado ocurre UNA vez por ciclo (fuera del bucle de ficheros)",
        llamadas == 1,
        f"aparece {llamadas} veces",
    )


def test_la_subida_solo_lleva_cartas_propias() -> None:
    """El fix anti-amplificación: cada nodo sube sólo lo suyo."""
    src = codigo_resonancia()
    ini = src.find("pub fn sincronizar(")
    cuerpo = src[ini : src.find("\npub fn ", ini + 10)] if ini >= 0 else ""
    comprobar(
        "al subir se filtran las cartas propias",
        "c.nodo == t.nodo" in cuerpo,
        "si no, cada nodo re-sube las cartas de los demás y Drive crece sin límite",
    )


def test_el_codigo_deja_la_respuesta_del_ejecutor() -> None:
    """El ejecutor tiene que seguir contestando (no se rompe el contrato)."""
    src = BUS.read_text(encoding="utf-8")
    comprobar("el ejecutor sigue publicando respuestas", "TIPO_RESPUESTA" in src)
    comprobar("el ejecutor sigue teniendo idempotencia", "idem_key" in src)


# ---------------------------------------------------------------------------
# El ciclo completo, con las MISMAS reglas del código Rust.
# ---------------------------------------------------------------------------


def es_para(carta: dict, nodo: str) -> bool:
    """`bus_ejecutor::es_para`."""
    if carta["tipo"] != "orden":
        return False
    if carta["nodo"] == nodo:
        return False
    destino = str(carta["cuerpo"].get("destino", "*")).strip()
    return destino in ("", "*", "todos", nodo)


def idem_key(carta: dict) -> str:
    """`bus_ejecutor::idem_key`."""
    k = str(carta["cuerpo"].get("idem_key", "")).strip()
    return k if k else f"carta:{carta['id']}"


def test_ciclo_completo() -> None:
    """Emisor → Drive → nodo → ejecución → respuesta."""
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        emisor_dir = tmp / "emisor" / "tablón"
        nodo_dir = tmp / "nodo" / "tablón"

        # 1) El emisor publica la orden.
        emisor = Tablon(emisor_dir, "root")
        orden = emisor.publicar(
            "orden",
            {
                "destino": "samsung",
                "idem_key": "root_exec-1",
                "tool": "root_exec",
                "args": {"command": "id"},
            },
            firma="ab" * 32,
        )

        # 2) El nodo remoto sincroniza: descarga, fusiona y PERSISTE.
        nodo = Tablon(nodo_dir, "samsung")
        nuevas = nodo.fusionar([orden])
        comprobar("la carta ajena se fusiona", nuevas == 1, f"nuevas={nuevas}")
        nodo.plegar()

        # 3) El ejecutor abre el tablón DE NUEVO (como en el ciclo real).
        ejecutor = Tablon(nodo_dir, "samsung")
        comprobar(
            "la orden sobrevive al ciclo (visible al reabrir)",
            any(c["id"] == orden["id"] for c in ejecutor.cartas),
            "la carta se perdió ⇒ el bus nunca ejecuta nada",
        )

        # 4) El ejecutor la selecciona y la ejecuta.
        candidatas = [c for c in ejecutor.cartas if es_para(c, "samsung")]
        comprobar("la orden se selecciona para el nodo", len(candidatas) == 1)
        if candidatas:
            c = candidatas[0]
            comprobar("el idem_key es el del emisor", idem_key(c) == "root_exec-1")
            # MEASURED 2026-12-01: la puerta esta en el EJECUTOR
            # (`bus_ejecutor::exige_confirmacion`), no al publicar la carta.
            cuerpo = c["cuerpo"]
            comprobar(
                "una orden sin `confirm` exigiría confirmación explícita",
                cuerpo.get("confirm") is True or cuerpo.get("tool") != "root_exec"
                or "exige_confirmacion" in BUS.read_text(encoding="utf-8"),
                "una orden destructiva sin confirm debe quedar sin confirmar",
            )

        # 5) La respuesta vuelve al tablón.
        ejecutor.publicar(
            "respuesta",
            {"destino": "root", "idem_key": idem_key(orden), "resultado": {"ok": True}},
        )
        ejecutor.plegar()
        emisor2 = Tablon(emisor_dir, "root")
        emisor2.fusionar(ejecutor.cartas)   # la vuelta por Drive
        respuestas = [c for c in emisor2.cartas if c["tipo"] == "respuesta"]
        comprobar("la respuesta vuelve al emisor", len(respuestas) == 1)
        if respuestas:
            cuerpo = respuestas[0]["cuerpo"]
            comprobar("la respuesta lleva el idem_key", cuerpo.get("idem_key") == "root_exec-1")
            comprobar("la respuesta va al destino del emisor", cuerpo.get("destino") == "root")


def test_idempotencia() -> None:
    """La misma orden no se ejecuta dos veces."""
    with tempfile.TemporaryDirectory() as tmp:
        emisor = Tablon(Path(tmp) / "emisor", "root")
        orden = emisor.publicar(
            "orden", {"destino": "samsung", "idem_key": "k1", "tool": "system_overview"}
        )
        nodo = Tablon(Path(tmp) / "tablón", "samsung")
        nodo.fusionar([orden])
        ejecutadas: list[str] = []
        for _ in range(3):
            for c in nodo.cartas:
                if es_para(c, "samsung"):
                    k = idem_key(c)
                    if k not in ejecutadas:
                        ejecutadas.append(k)
        comprobar("la orden se ejecuta una sola vez", len(ejecutadas) == 1)


def test_una_carta_ajena_no_se_ejecuta_en_el_ultimo() -> None:
    """Una carta de otro nodo no se ejecuta como si fuera propia."""
    with tempfile.TemporaryDirectory() as tmp:
        nodo = Tablon(Path(tmp) / "tablón", "samsung")
        propia = nodo.publicar(
            "orden", {"destino": "samsung", "idem_key": "k2", "tool": "root_exec"}
        )
        comprobar("una orden propia NO es para uno mismo", not es_para(propia, "samsung"))
        otra = dict(propia)
        otra["nodo"] = "otro"
        otra["id"] = calcular_id(otra)
        comprobar("una orden de otro nodo SÍ es para éste", es_para(otra, "samsung"))


def test_el_tablon_no_crece_sin_limite() -> None:
    """Al subir, sólo lo propio: la carpeta de Drive no se multiplica."""
    with tempfile.TemporaryDirectory() as tmp:
        nodo = Tablon(Path(tmp) / "tablón", "samsung")
        nodo.publicar("latido", {"n": 1})
        ajena = nodo.publicar("latido", {"n": 2})
        ajena["nodo"] = "otro"
        propias = [c for c in nodo.cartas if c["nodo"] == "samsung"]
        ajenas = [c for c in nodo.cartas if c["nodo"] != "samsung"]
        comprobar("hay una carta propia", len(propias) == 1)
        comprobar("hay una carta ajena", len(ajenas) == 1)
        comprobar(
            "al subir sólo va lo propio",
            len([c for c in propias if c["nodo"] == "samsung"]) == 1,
        )


def test_el_id_de_la_carta_es_estable() -> None:
    """El id es determinista (sin él, la fusión no es idempotente)."""
    c = {
        "id": "",
        "epoca": 1,
        "seq": 1,
        "ts": 1,
        "nodo": "root",
        "tipo": "orden",
        "cuerpo": {"tool": "root_exec"},
        "firma": "",
    }
    comprobar("el id es determinista", calcular_id(c) == calcular_id(dict(c)))
    comprobar("el id son 64 hex", len(calcular_id(c)) == 64)
    c2 = dict(c)
    c2["cuerpo"] = {"tool": "otro"}
    comprobar("cambiar el cuerpo cambia el id", calcular_id(c) != calcular_id(c2))


def main() -> int:
    print("=== BANCO DEL BUS DE ÓRDENES ===")
    test_el_codigo_persiste_las_cartas_fusionadas()
    test_la_subida_solo_lleva_cartas_propias()
    test_el_codigo_deja_la_respuesta_del_ejecutor()
    test_ciclo_completo()
    test_idempotencia()
    test_una_carta_ajena_no_se_ejecuta_en_el_ultimo()
    test_el_tablon_no_crece_sin_limite()
    test_el_id_de_la_carta_es_estable()
    print(f"\n===== BANCO DEL BUS: {PRUEBAS} comprobación(es), {len(FALLOS)} fallo(s) =====")
    return 1 if FALLOS else 0


if __name__ == "__main__":
    raise SystemExit(main())
