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
import struct, sys, re, hashlib, json

META_KEYS = ("NPUC_VERSION","NCP_VERSION","OPT_LEVEL","QUANT_MODE","QUANT_BW",
            "QUANT_DEV","SOC_TYPE","HW_CFU","FRAMEWORK","PROTOTXT","MODEL",
            "PROTOBIN","BINDING_IFM","BINDING_OFM","NCP_NAME","NCPCustom_Layer")

def u32(d, o): return struct.unpack_from("<I", d, o)[0]
def u16(d, o): return struct.unpack_from("<H", d, o)[0]

def parse_metadata(d):
    """Extrae el bloque clave/valor recorriendo el fichero."""
    meta = {}
    for key in META_KEYS:
        i = d.find(key.encode())
        if i < 0:
            continue
        # detras de la clave: bytes de relleno + longitud u8 + valor
        j = i + len(key)
        # saltar NULs de relleno
        while j < len(d) and d[j] == 0 and (j - i - len(key)) < 3:
            j += 1
        if j >= len(d):
            continue
        n = d[j]
        if 0 < n < 128 and j + 1 + n <= len(d):
            val = d[j+1:j+1+n]
            if all(32 <= b < 127 for b in val):
                meta[key] = val.decode("ascii")
                continue
        meta[key] = "<binario:%d bytes>" % n
    return meta

def op_inventory(d, limit=60):
    """Inventario de tokens de operador hallados en el payload."""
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
    d = open(path, "rb").read()
    out = {"file": path.split("/")[-1], "size": len(d),
           "sha256": hashlib.sha256(d).hexdigest()}
    if d[4:8] != b"ENNC":
        out["error"] = "no es ENNC (magic=%r)" % d[4:8]
        return out
    out["magic"] = "ENNC"
    out["header_size"] = u32(d, 0)
    out["n_sections"] = u16(d, 0x0A)
    out["header_table"] = [u16(d, 0x0C + 2 * i) for i in range(8)]
    out["metadata"] = parse_metadata(d)
    out["ops"] = op_inventory(d)
    # El payload NCP: desde el offset del nombre NCP_NAME hasta el final.
    i = d.find(b"NCP_NAME")
    if i >= 0:
        j = i + 8
        while j < len(d) and d[j] == 0:
            j += 1
        n = d[j] if j < len(d) else 0
        if 0 < n < 128:
            out["ncp_name"] = d[j+1:j+1+n].decode("ascii", "replace")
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
            m = r["metadata"]
            print("  NPUC=%s  NCP=%s  OPT=%s  SOC=%s  FW=%s" % (
                m.get("NPUC_VERSION"), m.get("NCP_VERSION"), m.get("OPT_LEVEL"),
                m.get("SOC_TYPE"), m.get("FRAMEWORK")))
            print("  QUANT mode=%s bw=%s dev=%s  HW_CFU=%s  IFM=%s OFM=%s" % (
                m.get("QUANT_MODE"), m.get("QUANT_BW"), m.get("QUANT_DEV"),
                m.get("HW_CFU"), m.get("BINDING_IFM"), m.get("BINDING_OFM")))
            print("  NCP_NAME=%s" % r.get("ncp_name"))
            print("  ops:", list(r["ops"].items())[:10])
    if a.strict and any("error" in r for r in res):
        sys.exit(1)
