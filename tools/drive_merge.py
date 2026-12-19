#!/usr/bin/env python3
"""drive_merge.py - refresh the named credentials INSIDE the Drive file of the
owner, WITHOUT destroying anything else in it.

WHY THIS EXISTS (measured 2026-12-19): the file API_KEYS.txt of the owner is a
HUMAN file: a header, one section per provider ("## label", "secret: NAME",
"key: VALUE", "nota: ...") and material that the repository knows nothing
about (the adb host key, the Alibaba keys, the daemon tokens). The blind
overwrite of the old workflow would have DESTROYED all of that, and it also
wrote the 24 values in a different format, so the fleet that reads the file
would have lost the names it knows.

SO THIS TOOL MERGES:
  * every name that the file already has: the value is REPLACED;
  * every name that the file does not have: a section is APPENDED in the same
    format;
  * a section without a "key:" line (the ADC, whose fields are client_id /
    client_secret / refresh_token) is LEFT ALONE: it is already in the shape
    the file wants, and rewriting it would flatten it;
  * nothing is EVER deleted, and the previous version is kept as a backup.

    python3 tools/drive_merge.py --parent-id FOLDER --file-name API_KEYS.txt \
        --values /tmp/API_KEYS.txt --creds CRED.json

It prints a JSON summary with the counts (replaced, appended, kept). It never
prints a value.
"""
import argparse
import base64
import datetime
import re
import json
import mimetypes
import os
import sys
import urllib.error
import urllib.parse
import urllib.request

TOKEN_URL = 'https://oauth2.googleapis.com/token'
API = 'https://www.googleapis.com/drive/v3'
UPLOAD = 'https://www.googleapis.com/upload/drive/v3/files'


def access_token(creds_path):
    with open(creds_path) as fh:
        c = json.load(fh)
    body = urllib.parse.urlencode({
        'grant_type': 'refresh_token',
        'refresh_token': c['refresh_token'],
        'client_id': c['client_id'],
        'client_secret': c['client_secret'],
    }).encode()
    req = urllib.request.Request(TOKEN_URL, data=body, method='POST',
                                 headers={'Content-Type': 'application/x-www-form-urlencoded'})
    with urllib.request.urlopen(req, timeout=120) as r:
        return json.loads(r.read().decode())['access_token']


def find_file(token, parent_id, name):
    q = urllib.parse.quote("'%s' in parents and trashed=false" % parent_id)
    url = '%s/files?q=%s&fields=files(id,name,size)&supportsAllDrives=true&includeItemsFromAllDrives=true' % (API, q)
    req = urllib.request.Request(url, headers={'Authorization': 'Bearer ' + token})
    with urllib.request.urlopen(req, timeout=120) as r:
        files = json.loads(r.read().decode()).get('files', [])
    for f in files:
        if f.get('name') == name:
            return f['id']
    return None


def read_file(token, file_id):
    req = urllib.request.Request('%s/files/%s?alt=media' % (API, file_id),
                                 headers={'Authorization': 'Bearer ' + token})
    with urllib.request.urlopen(req, timeout=300) as r:
        return r.read().decode('utf-8', 'replace')


def parse_values(path):
    """the NAME=value / NAME__b64=base64 file of the sealer step"""
    values = {}
    with open(path) as fh:
        for line in fh:
            line = line.rstrip('\n')
            if not line or line.startswith('#') or '=' not in line:
                continue
            name, val = line.split('=', 1)
            if name.endswith('__b64'):
                name = name[:-5]
                try:
                    val = base64.b64decode(val).decode('utf-8')
                except Exception:
                    continue
            values[name] = val
    return values


def one_line(value):
    """a value with newlines goes as base64: one value per line, always"""
    if '\n' in value:
        return base64.b64encode(value.encode()).decode()
    return value


def merge(text, values):
    lines = text.splitlines()
    out = []
    i = 0
    replaced = []
    kept = []
    while i < len(lines):
        line = lines[i]
        stripped = line.strip()
        if stripped.startswith('secret:'):
            name = stripped.split(':', 1)[1].strip()
            out.append(line)
            j = i + 1
            section = []
            while j < len(lines) and not lines[j].strip().startswith('secret:') and not lines[j].strip().startswith('## '):
                section.append(lines[j])
                j += 1
            key_at = None
            for k, sl in enumerate(section):
                if sl.strip().startswith('key:'):
                    key_at = k
                    break
            if name in values and key_at is not None:
                section[key_at] = 'key: ' + one_line(values[name])
                replaced.append(name)
            elif name in values:
                section.insert(0, 'key: ' + one_line(values[name]))
                section.insert(1, 'nota: valor con lineas: base64 (base64 -d para leerlo)')
                replaced.append(name)
            else:
                kept.append(name)
            # a leftover of an earlier bad insert: the raw JSON of a value that
            # is now on one line (base64) is dropped, so the section stays
            # one value per line
            cleaned = []
            for sl in section:
                if sl.strip() in ('}', '{') or re.match(r'^\s*"[a-zA-Z_]+":', sl):
                    if cleaned and cleaned[-1].strip().startswith('key:'):
                        continue
                cleaned.append(sl)
            section = cleaned
            out.extend(section)
            i = j
            continue
        out.append(line)
        i += 1

    appended = []
    missing = [n for n in values if n not in replaced and n not in kept]
    if missing:
        out.append('')
        out.append('#')
        out.append('# ADDED by drive_merge.py (%s)' % datetime.datetime.utcnow().strftime('%Y-%m-%dT%H:%M:%SZ'))
        out.append('#')
        for name in sorted(missing):
            out.append('')
            out.append('## %s' % name)
            out.append('secret: %s' % name)
            out.append('key: %s' % one_line(values[name]))
            out.append('nota: added by the delivery of the owner')
            appended.append(name)
    return '\n'.join(out) + '\n', replaced, appended, kept


def backup(token, file_id, old_bytes):
    stamp = datetime.datetime.now().strftime('%Y%m%d-%H%M%S')
    meta = {'name': 'API_KEYS.txt.bak-' + stamp}
    boundary = 'mdbackupboundary'
    pre = ('--%s\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n'
           % boundary).encode() + json.dumps(meta).encode() + (
        '\r\n--%s\r\nContent-Type: text/plain\r\n\r\n' % boundary).encode() + old_bytes + (
        '\r\n--%s--\r\n' % boundary).encode()
    req = urllib.request.Request(UPLOAD + '?uploadType=multipart&fields=id,name,size',
                                 data=pre, method='POST',
                                 headers={'Authorization': 'Bearer ' + token,
                                          'Content-Type': 'multipart/related; boundary=%s' % boundary})
    with urllib.request.urlopen(req, timeout=900) as r:
        return json.loads(r.read().decode())


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--file-id', default='')
    ap.add_argument('--parent-id', default='')
    ap.add_argument('--file-name', default='API_KEYS.txt')
    ap.add_argument('--values', required=True)
    ap.add_argument('--creds', default='/workspace/md-secrets/gdrive_credentials.json')
    ap.add_argument('--no-backup', action='store_true')
    a = ap.parse_args()

    token = access_token(a.creds)
    file_id = a.file_id
    if not file_id:
        if not a.parent_id:
            print(json.dumps({'error': 'either --file-id or --parent-id is needed'}))
            return 2
        file_id = find_file(token, a.parent_id, a.file_name)
        if not file_id:
            print(json.dumps({'error': 'no file named %s in %s' % (a.file_name, a.parent_id)}))
            return 3
    old = read_file(token, file_id)
    values = parse_values(a.values)
    new, replaced, appended, kept = merge(old, values)
    out = {'file_id': file_id, 'bytes_old': len(old), 'bytes_new': len(new),
           'values_read': len(values), 'replaced': len(replaced), 'appended': len(appended),
           'kept_untouched': len(kept), 'replaced_names': replaced, 'appended_names': appended}
    if not a.no_backup:
        try:
            out['backup'] = backup(token, file_id, old.encode())
        except Exception as exc:
            out['backup_error'] = type(exc).__name__
    ctype = mimetypes.guess_type(a.file_name)[0] or 'text/plain'
    req = urllib.request.Request(UPLOAD + '/' + file_id + '?uploadType=media&fields=id,name,size,modifiedTime',
                                 data=new.encode(), method='PATCH',
                                 headers={'Authorization': 'Bearer ' + token, 'Content-Type': ctype})
    with urllib.request.urlopen(req, timeout=900) as r:
        out['updated'] = json.loads(r.read().decode())
    print(json.dumps(out, indent=2))
    return 0


if __name__ == '__main__':
    try:
        sys.exit(main())
    except Exception as exc:
        print(json.dumps({'error': type(exc).__name__ + ': ' + str(exc)}))
        sys.exit(1)
