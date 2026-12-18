#!/usr/bin/env python3
# THE BYTES OF THE ORIGINAL: the corpus keeps the bytes_hex of the answer.
# The decoded fields do NOT say if a field is ON the wire (the decoder
# shows the default of an absent field), so the presence of every field is
# read from the bytes (the wire format of the protobuf) and compared with
# what the port answers.
import json, re, collections

CONTRACT = './artifacts/re/contract/contract_rpc_generated.rs'
PORT = './artifacts/re/port/port_generated.rs'

def contract_fields():
    # {module::Struct: {json_name: number}}
    text = open(CONTRACT, encoding='utf-8').read()
    out = {}
    module = None
    struct = None
    field = None
    for line in text.split(chr(10)):
        s = line.strip()
        m = re.match(r'pub mod ([a-z0-9_]+) \{', s)
        if m:
            module = m.group(1)
            continue
        m = re.match(r'pub struct ([A-Za-z0-9_]+) \{', s)
        if m:
            struct = module + '::' + m.group(1)
            out.setdefault(struct, {})
            field = None
            continue
        m = re.match(r'/// The field `([a-z0-9_]+)` \(number (\d+)\)\.', s)
        if m and struct:
            field = {'snake': m.group(1), 'number': int(m.group(2)), 'json': None}
            continue
        m = re.match(r'#\[serde\(default, rename = "([A-Za-z0-9_]+)"\)\]', s)
        if m and field:
            field['json'] = m.group(1)
            out[struct][field['json']] = field['number']
            field = None
            continue
        if s.startswith('pub ') and ':' in s and struct and field is None:
            name = s[4:].split(':')[0].strip()
            out[struct].setdefault(name, None)
    return out

def response_type(method):
    text = open(PORT, encoding='utf-8').read()
    snake = re.sub(r'(?<!^)(?=[A-Z])', '_', method).lower()
    idx = text.find('fn ' + snake + '(&self, request:')
    if idx < 0:
        return None
    seg = text[idx:idx + 1200]
    m = re.search(r'Result<\s*crate::antigravity_rpc::contract::([a-z0-9_]+)::([A-Za-z0-9_]+)', seg)
    if not m:
        return None
    return m.group(1) + '::' + m.group(2)

def varint(data, at):
    value = 0
    shift = 0
    while at < len(data):
        byte = data[at]
        at += 1
        value |= (byte & 0x7F) << shift
        if not (byte & 0x80):
            break
        shift += 7
    return value, at

def fields_on_the_wire(hexstr):
    # THE TOP-LEVEL FIELDS of the answer (the tags of the wire format).
    try:
        data = bytes.fromhex(hexstr)
    except Exception:
        return None
    out = set()
    at = 0
    while at < len(data):
        tag, at = varint(data, at)
        field = tag >> 3
        wire = tag & 7
        out.add(field)
        if wire == 0:
            _, at = varint(data, at)
        elif wire == 2:
            length, at = varint(data, at)
            at += length
        elif wire == 5:
            at += 4
        elif wire == 1:
            at += 8
        else:
            break
    return out

if __name__ == '__main__':
    fields = contract_fields()
    print('types parsed:', len(fields))
    print('GetMendelFlagsResponse:', fields.get('exa_cortex_pb::GetMendelFlagsResponse'))
    print('response of GetMendelFlags:', response_type('GetMendelFlags'))
    print('bytes of GetMendelFlags:', fields_on_the_wire('0a001000'))
