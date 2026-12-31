use std::io;
use std::path::Path;

/// 路径先由文件系统规范化；比较时仅消除 Windows 的大小写与扩展路径前缀差异。
pub fn same_path(left: &Path, right: &Path) -> io::Result<bool> {
    let left = left.canonicalize()?;
    let right = right.canonicalize()?;
    #[cfg(windows)]
    {
        Ok(left
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&right.as_os_str().to_string_lossy()))
    }
    #[cfg(not(windows))]
    {
        Ok(left == right)
    }
}
