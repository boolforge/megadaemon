// unseal_secrets.mjs - run on the OWNER's machine, with the keypair.
// usage: node unseal_secrets.mjs <publicKeyFile> <privateKeyFile> <sealedBlob> [outFile]
// Without outFile the plaintext goes to stdout.
//
// NOTE THE ASYMMETRY (MEASURED against libsodium-wrappers-sumo 2.x):
//   crypto_box_seal(plaintext, publicKey)                 -> TWO arguments
//   crypto_box_seal_open(ciphertext, publicKey, privateKey) -> THREE arguments
// The wrapper's seal_open deviates from the C API and demands the private key.
// Its third parameter is NOT an output format (that is the fourth, optional one).
import sodium from 'libsodium-wrappers-sumo';
import { readFileSync, writeFileSync } from 'node:fs';

await sodium.ready;
const [pkFile, skFile, blobFile, outFile] = process.argv.slice(2);
if (!pkFile || !skFile || !blobFile) {
  console.error('usage: unseal_secrets.mjs <publicKeyFile> <privateKeyFile> <sealedBlob> [outFile]');
  process.exit(2);
}
const pk = sodium.from_base64(readFileSync(pkFile, 'utf8').trim(), sodium.base64_variants.ORIGINAL);
const sk = sodium.from_base64(readFileSync(skFile, 'utf8').trim(), sodium.base64_variants.ORIGINAL);
const sealed = sodium.from_base64(readFileSync(blobFile, 'utf8').trim(), sodium.base64_variants.ORIGINAL);
const plain = sodium.crypto_box_seal_open(sealed, pk, sk);
if (outFile) { writeFileSync(outFile, plain); console.log('written: ' + outFile); }
else { process.stdout.write(plain); }