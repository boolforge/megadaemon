// seal_secrets.mjs - run INSIDE a runner of boolforge/megadaemon.
// Seals the named credentials (from the env) into a NaCl box addressed to the
// owner's public key. The LOG prints the inventory only (name + length); the
// ciphertext goes to a file. The key never appears in argv, in the log, or in a
// plaintext artifact of a public repository.
//
// usage: node tools/seal_secrets.mjs <publicKeyFile> <outFile> [NAME ...]
import sodium from 'libsodium-wrappers-sumo';
import { readFileSync, writeFileSync } from 'node:fs';

await sodium.ready;
const args = process.argv.slice(2);
const pkFile = args[0], outFile = args[1], names = args.slice(2);
if (!pkFile || !outFile || names.length === 0) {
  console.error('usage: seal_secrets.mjs <publicKeyFile> <outFile> [NAME ...]');
  process.exit(2);
}
const pk = sodium.from_base64(readFileSync(pkFile, 'utf8').trim(), sodium.base64_variants.ORIGINAL);
const data = {};
for (const n of names) {
  const v = process.env[n];
  if (v !== undefined && v !== null && v !== '') data[n] = v;
}
const plain = Buffer.from(JSON.stringify(data, null, 2), 'utf8');
// TWO arguments only: a third one makes the wrapper throw.
const sealed = sodium.crypto_box_seal(plain, pk);
writeFileSync(outFile, sodium.to_base64(sealed, sodium.base64_variants.ORIGINAL));
console.log('sealed ' + Object.keys(data).length + ' credentials into ' + outFile);
for (const k of Object.keys(data)) console.log('  ' + k + '  len=' + data[k].length);
const missing = names.filter((n) => !(n in data));
if (missing.length) console.log('  (absent in this run: ' + missing.join(', ') + ')');
