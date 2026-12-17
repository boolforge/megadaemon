fn check_dev_tools_active_port(
    &self,
    request: crate::antigravity_rpc::contract::exa_cortex_pb::CheckDevToolsActivePortRequest,
) -> Result<
    crate::antigravity_rpc::contract::exa_cortex_pb::CheckDevToolsActivePortResponse,
    PortError,
> {
    let home = match std::env::var("HOME") {
        Ok(h) => h,
        Err(_) => {
            return Err(PortError {
                message: "failed to get user home directory".to_string(),
            })
        }
    };
    let p1 = std::path::Path::new(&home)
        .join(".config")
        .join("google-chrome")
        .join("DevToolsActivePort");
    let p2 = std::path::Path::new(&home)
        .join(".config")
        .join("chromium")
        .join("DevToolsActivePort");
    for path in [p1, p2] {
        if let Ok(content) = std::fs::read_to_string(&path) {
            let first_line = content.lines().next().unwrap_or("").trim().to_string();
            if !first_line.is_empty() {
                return Ok(crate::antigravity_rpc::contract::exa_cortex_pb::CheckDevToolsActivePortResponse {
                exists: Some(first_line),
            });
            }
        }
    }
    Ok(
        crate::antigravity_rpc::contract::exa_cortex_pb::CheckDevToolsActivePortResponse {
            exists: None,
        },
    )
}
