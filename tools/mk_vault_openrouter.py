import json, os
key = os.environ["OPENROUTER_API_KEY"].strip()
vault = {
    "default_model": "openrouter-free",
    "providers": [
        {
            "id": "openrouter-free",
            "name": "OpenRouter (key del jefe)",
            "vendor": "OpenRouter",
            "endpoint": "https://openrouter.ai/api/v1/chat/completions",
            "model": "openai/gpt-4o-mini",
            "api_key": key,
            "auth_type": "bearer",
            "tier": "free",
            "enabled": True,
        }
    ],
}
ruta = os.path.join(os.environ["MEGADAEMON_STATE_DIR"], "providers.json")
fd = os.open(ruta, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
with os.fdopen(fd, "w") as f:
    json.dump(vault, f)
print("vault escrito:", ruta, "mode", oct(os.stat(ruta).st_mode & 0o777))
