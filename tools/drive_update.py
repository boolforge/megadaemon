#!/usr/bin/env python3
"""drive_update.py — replaces the content of a file of Google Drive IN PLACE,
keeping the previous version as a backup. Zero dependencies (urllib only), the
same style as tools/drive_push.py.

    python3 tools/drive_update.py --file-id ID --file RUTA [--creds CRED_JSON]

It never prints the access token (only its sha16) and never prints the content.
The backup goes to the OWNER'S PRIVATE Drive root (no --parents), never into a
shared folder.
"""
import argparse
import datetime
import hashlib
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


def multipart(meta, data, ctype, boundary):
    pre = ('--' + boundary + '\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n'
           + json.dumps(meta) + '\r\n--' + boundary + '\r\nContent-Type: ' + ctype + '\r\n\r\n').encode()
    post = ('\r\n--' + boundary + '--\r\n').encode()
    return pre + data + post


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--file-id', required=True)
    ap.add_argument('--file', required=True)
    ap.add_argument('--creds', default='/workspace/md-secrets/gdrive_credentials.json')
    ap.add_argument('--no-backup', action='store_true')
    a = ap.parse_args()
    tok = access_token(a.creds)
    cab = {'Authorization': 'Bearer ' + tok}
    data = open(a.file, 'rb').read()
    out = {'file_id': a.file_id, 'bytes_new': len(data),
           'sha256_new': hashlib.sha256(data).hexdigest(),
           'token_sha16': hashlib.sha256(tok.encode()).hexdigest()[:16]}
    if not a.no_backup:
        try:
            req = urllib.request.Request(API + '/files/' + a.file_id + '?alt=media', headers=cab)
            with urllib.request.urlopen(req, timeout=300) as r:
                old = r.read()
            if old:
                stamp = datetime.datetime.now().strftime('%Y%m%d-%H%M%S')
                meta = {'name': 'API_KEYS.txt.bak-' + stamp}
                ctype = 'text/plain'
                payload = multipart(meta, old, ctype, 'mdbackupboundary')
                req2 = urllib.request.Request(
                    UPLOAD + '?uploadType=multipart&fields=id,name,size',
                    data=payload, method='POST',
                    headers={**cab, 'Content-Type': 'multipart/related; boundary=mdbackupboundary'})
                with urllib.request.urlopen(req2, timeout=900) as r:
                    res = json.loads(r.read().decode())
                out['backup_id'] = res.get('id')
                out['backup_name'] = res.get('name')
        except urllib.error.HTTPError as e:
            out['backup_error'] = 'HTTP ' + str(e.code)
        except Exception as e:
            out['backup_error'] = type(e).__name__
    ctype = mimetypes.guess_type(os.path.basename(a.file))[0] or 'application/octet-stream'
    req = urllib.request.Request(
        UPLOAD + '/' + a.file_id + '?uploadType=media&fields=id,name,size,modifiedTime',
        data=data, method='PATCH', headers={**cab, 'Content-Type': ctype})
    with urllib.request.urlopen(req, timeout=900) as r:
        out['updated'] = json.loads(r.read().decode())
    print(json.dumps(out, indent=2))


if __name__ == '__main__':
    try:
        main()
    except Exception as exc:
        print(json.dumps({'error': type(exc).__name__ + ': ' + str(exc)}))
        sys.exit(1)
