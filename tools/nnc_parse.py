#!/usr/bin/env python3
"""Parser del contenedor ENNC (EDEN Neural Container) del NPU de Exynos 2100.

Formato MEDIDO sobre los .nnc reales del ROM G998BXXSBGXED (Dr.Ketan U08):

  +0x00 u32      header_size (= 0x1C)
  +0x04 char[4]  "ENNC"
  +0x0A u16      numero de secciones declaradas (= 0x12 = 18)
  +0x0C u16[8]   tabla de offsets de cabecera
  +0x1C u32      (= 0x12) numero de entradas de metadatos/secciones
  +0x20 ...      tabla de secciones y bloques

Bloque de metadatos (a partir de ~0x1290 en los modelos medidos):
  [u32 key_len][key ascii][u8 val_len][val ascii]  repetido
  claves vistas: NPUC_VERSION, NCP_VERSION, OPT_LEVEL, QUANT_MODE, QUANT_BW,
  QUANT_DEV, SOC_TYPE, HW_CFU, FRAMEWORK, PROTOTXT, MODEL, PROTOBIN,
  BINDING_IFM, BINDING_OFM, NCP_NAME, NCPCustom_Layer.

La seccion NCP (NCP_NAME) es el GRAFO COMPILADO que ejecuta el NPU.
"""
import hashlib
import json
import re
import struct
import sys
from pathlib import Path

META_KEYS = ("NPUC_VERSION","NCP_VERSION","OPT_LEVEL","QUANT_MODE","QUANT_BW",
            "QUANT_DEV","SOC_TYPE","HW_CFU","FRAMEWORK","PROTOTXT","MODEL",
            "PROTOBIN","BINDING_IFM","BINDING_OFM","NCP_NAME","NCPCustom_Layer")

def u32(d, o): return struct.unpack_from("<I", d, o)[0]
def u16(d, o): return struct.unpack_from("<H", d, o)[0]

def parse_metadata(d):
    """Extrae candidatos TLV acotados; no acepta coincidencias de texto sueltas.

    El formato documentado es [u32 key_len][key][u8 value_len][value]. Como
    no tenemos muestras binarias versionadas para fijar el inicio exacto del
    bloque, recorremos el archivo buscando registros completos, pero exigimos
    longitudes coherentes, clave conocida y valor ASCII imprimible. Los
    offsets y conflictos se devuelven para que el resultado sea auditable.
    """
    found = {}
    conflicts = {}
    offsets = {}
    pos = 0
    while pos + 5 <= len(d):
        key_len = u32(d, pos)
        if not 1 <= key_len <= 64:
            pos += 1
            continue
        key_start = pos + 4
        key_end = key_start + key_len
        if key_end >= len(d):
            pos += 1
            continue
        try:
            key = d[key_start:key_end].decode("ascii")
        except UnicodeDecodeError:
            pos += 1
            continue
        if key not in META_KEYS:
            pos += 1
            continue
        value_len = d[key_end]
        value_end = key_end + 1 + value_len
        if not 0 < value_len <= 127 or value_end > len(d):
            pos += 1
            continue
        value_bytes = d[key_end + 1:value_end]
        if not all(32 <= byte < 127 for byte in value_bytes):
            pos += 1
            continue
        value = value_bytes.decode("ascii")
        if key in found and found[key] != value:
            conflicts.setdefault(key, [found[key]]).append(value)
        else:
            found[key] = value
            offsets.setdefault(key, []).append(pos)
        pos = value_end
    for key in conflicts:
        found.pop(key, None)
    return found, offsets, conflicts

def op_inventory(d, limit=60):
    """Candidatos heurísticos de nombres de operador en los bytes del archivo."""
    ops = {}
    for m in re.finditer(rb"[A-Za-z][A-Za-z0-9_]{3,48}", d):
        s = m.group(0).decode()
        low = s.lower()
        for pat in ("conv2d","conv3d","depthwise","pool","relu","softmax","matmul",
                    "elementwise","concat","resize","lstm","gru","transpose",
                    "quantize","dequant","sigmoid","tanh","argmax","batchnorm",
                    "prelu","layer_norm","batch_norm","add","mul","sub","div",
                    "pad","slice","split","concat","upsample","interp"):
            if pat in low:
                ops[s] = ops.get(s, 0) + 1
                break
    return dict(sorted(ops.items(), key=lambda kv: (-kv[1], kv[0]))[:limit])

def parse(path):
    d = Path(path).read_bytes()
    out = {"file": Path(path).name, "size": len(d),
           "sha256": hashlib.sha256(d).hexdigest()}
    if len(d) < 0x20:
        out["error"] = "cabecera ENNC truncada"
        return out
    if d[4:8] != b"ENNC":
        out["error"] = "no es ENNC (magic=%r)" % d[4:8]
        return out
    out["magic"] = "ENNC"
    out["header_size"] = u32(d, 0)
    out["n_sections"] = u16(d, 0x0A)
    out["header_table"] = [u16(d, 0x0C + 2 * i) for i in range(8)]
    if out["header_size"] != 0x1C:
        out["error"] = "header_size inesperado: 0x%x" % out["header_size"]
        return out
    if not 1 <= out["n_sections"] <= 256:
        out["error"] = "n_sections fuera de rango"
        return out
    metadata, offsets, conflicts = parse_metadata(d)
    out["metadata_candidates"] = metadata
    out["metadata_offsets"] = offsets
    if conflicts:
        out["metadata_conflicts"] = conflicts
    # The binary operator-name scan is heuristic; it is not an op inventory.
    out["operator_name_candidates"] = op_inventory(d)
    if "NCP_NAME" in metadata:
        out["ncp_name_candidate"] = metadata["NCP_NAME"]
    return out

if __name__ == "__main__":
    import argparse
    ap = argparse.ArgumentParser(description="dump de contenedores ENNC (NPU Exynos 2100)")
    ap.add_argument("files", nargs="+")
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--strict", action="store_true")
    a = ap.parse_args()
    res = [parse(f) for f in a.files]
    if a.json:
        print(json.dumps(res, indent=2, ensure_ascii=False))
    else:
        for r in res:
            print("=" * 90)
            print("%s  %d bytes" % (r["file"], r["size"]))
            if "error" in r:
                print("  ERROR:", r["error"]); continue
            m = r.get("metadata_candidates", {})
            print("  NPUC=%s  NCP=%s  OPT=%s  SOC=%s  FW=%s" % (
                m.get("NPUC_VERSION"), m.get("NCP_VERSION"), m.get("OPT_LEVEL"),
                m.get("SOC_TYPE"), m.get("FRAMEWORK")))
            print("  QUANT mode=%s bw=%s dev=%s  HW_CFU=%s  IFM=%s OFM=%s" % (
                m.get("QUANT_MODE"), m.get("QUANT_BW"), m.get("QUANT_DEV"),
                m.get("HW_CFU"), m.get("BINDING_IFM"), m.get("BINDING_OFM")))
            print("  NCP_NAME candidate=%s" % r.get("ncp_name_candidate"))
            print("  operator-name candidates:", list(r["operator_name_candidates"].items())[:10])
            if r.get("metadata_conflicts"):
                print("  metadata conflicts:", r["metadata_conflicts"])
    if a.strict and any("error" in r or "metadata_conflicts" in r for r in res):
        sys.exit(1)
