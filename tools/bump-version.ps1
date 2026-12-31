# 森屿统一版本入口，保留 Windows 原有命令行参数。
# .\tools\bump-version.ps1 0.5.6 -AndroidVersionCode 5006 -DryRun
param(
    [Parameter(Mandatory = $true, Position = 0)]
    [string]$Version,
    [switch]$DryRun,
    [int]$AndroidVersionCode
)
$ErrorActionPreference = "Stop"
$versionArguments = @($Version)
if ($DryRun) { $versionArguments += "--dry-run" }
if ($PSBoundParameters.ContainsKey("AndroidVersionCode")) {
    $versionArguments += @("--android-code", "$AndroidVersionCode")
}
& node (Join-Path $PSScriptRoot "mori-version.mjs") @versionArguments
if ($LASTEXITCODE -ne 0) { throw "版本核对或写入失败。" }
