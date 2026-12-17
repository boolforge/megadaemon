# Live probe evidence

These are answers of the ORIGINAL engine captured live on the phone on 2026-12-17
(before the phone froze and its tunnel died). They are the evidence of the
mechanism that the corpus uses:

* the engine speaks **Connect RPC** over **HTTPS with a self-signed certificate** on
  127.0.0.1:45157 (a plain HTTP probe answers: 400 Bad Request, Client sent an HTTP
  request to an HTTPS server);
* the request needs the header x-codeium-csrf-token with the token that the SPA
  publishes in window.__APP_CONFIG__.csrfToken (read from http://127.0.0.1:44335/),
  plus Connect-Protocol-Version: 1;
* Content-Type: application/proto gives the **raw protobuf message** of the engine
  (the byte-exact oracle); application/json gives the same message decoded;
* only exa.language_server_pb.LanguageServerService is registered in the mux of the
  engine; every other service falls through to the web bundle (the SPA index).
