fn read_dir(
    &self,
    request: crate::antigravity_rpc::contract::antigravity_localharness::ReadDirRequest,
) -> Result<crate::antigravity_rpc::contract::antigravity_localharness::ReadDirResponse, PortError>
{
    let path_str = request
        .path
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_default();
    let path =
        match crate::antigravity_rpc::contract::fs::PathFromURIStringAndFS(&path_str, &self.fs) {
            Ok(p) => p,
            Err(_) => {
                return Err(PortError {
                    message: "failed to parse uri".to_string(),
                })
            }
        };
    let entries = match path.ReadDir() {
        Ok(e) => e,
        Err(_) => {
            return Err(PortError {
                message: "failed to read directory".to_string(),
            })
        }
    };
    Ok(
        crate::antigravity_rpc::contract::antigravity_localharness::ReadDirResponse {
            entries,
            truncated: None,
        },
    )
}
