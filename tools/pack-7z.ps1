# 将当前版本的 MoriTavern 便携程序和说明打包为 7z。-Build 先执行完整发行构建。
# 不依赖单独发布的测试服务器。-SevenZip 可传入压缩器路径。
param(
    [switch]$Build,
    [string]$SevenZip = ""
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
. (Join-Path $Root "tools\Write-BuildStamp.ps1")

. (Join-Path $Root 'launcher/src/Portable.ps1')

function Find-SevenZipExe([string]$Explicit) {
    if ($Explicit) {
        if (Test-Path -LiteralPath $Explicit -PathType Leaf) { return (Get-Item -LiteralPath $Explicit).FullName }
        throw "指定的 7z.exe 不存在:$Explicit"
    }
    $cmd = Get-Command 7z.exe -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($cmd) { return $cmd.Source }
    foreach ($regRoot in @("HKLM:\SOFTWARE\7-Zip", "HKCU:\SOFTWARE\7-Zip")) {
        foreach ($key in @("Path64", "Path")) {
            $dir = (Get-ItemProperty -Path $regRoot -Name $key -ErrorAction SilentlyContinue).$key
            if ($dir) {
                $candidate = Join-Path $dir "7z.exe"
                if (Test-Path $candidate) { return $candidate }
            }
        }
    }
    foreach ($dir in @("$env:ProgramFiles\7-Zip", "${env:ProgramFiles(x86)}\7-Zip")) {
        $candidate = Join-Path $dir "7z.exe"
        if (Test-Path $candidate) { return $candidate }
    }
    return $null
}

Write-Host "========== MoriTavern Pack 7z ==========" -ForegroundColor Cyan
if ($Build) {
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $Root 'build.ps1') -Dist
    if ($LASTEXITCODE -ne 0) { throw "构建失败，已中止打包。" }
}

$layout = Get-MoriPortableLayout -Root $Root
Assert-MoriArtifact -Root $Root -ExePath $layout.Exe -CheckSources
$dist = Join-Path $Root 'dist'
$name = Split-Path -Leaf $layout.Directory
$archive = Join-Path $dist "MoriTavern-v$($layout.Version)-win64-portable.7z"
$stage = Join-Path $dist ('.mori-package-' + [guid]::NewGuid().ToString('N'))
$folder = Join-Path $stage $name
$pending = Join-Path $stage 'verified.7z'
$sevenZip = Find-SevenZipExe $SevenZip
$files = @('MoriTavern.exe', 'MoriTavern.exe.build.json', 'LICENSE.txt', 'README.txt')

# 只打包白名单中的四个文件。使用过的目录里可能还有旧版本、配置或资料库。
New-Item -Path $stage -ItemType Directory -ErrorAction Stop | Out-Null
try {
    New-Item -Path $folder -ItemType Directory -ErrorAction Stop | Out-Null
    foreach ($file in $files) {
        Copy-Item -LiteralPath (Join-Path $layout.Directory $file) -Destination (Join-Path $folder $file) -ErrorAction Stop
    }
    Assert-MoriArtifact -Root $Root -ExePath (Join-Path $folder 'MoriTavern.exe')
    Push-Location -LiteralPath $stage
    try {
        # Windows PowerShell 会把部分原生进度输出解释为错误，按压缩器退出码判断。
        $ErrorActionPreference = 'Continue'
        if ($sevenZip) {
            & $sevenZip a -t7z -mx=9 -y $pending $name
            if ($LASTEXITCODE -ne 0) { throw "7-Zip 压缩失败。" }
            & $sevenZip t $pending > $null
            if ($LASTEXITCODE -ne 0) { throw "7-Zip 完整性校验失败。" }
        } else {
            $bsdtar = Join-Path $env:SystemRoot 'System32\tar.exe'
            if (-not (Test-Path -LiteralPath $bsdtar -PathType Leaf)) {
                throw "未找到 7-Zip 或系统 bsdtar，请用 -SevenZip 指定路径。"
            }
            & $bsdtar -cf $pending --format=7zip $name
            if ($LASTEXITCODE -ne 0) { throw "bsdtar 压缩失败。" }
            $entries = @(& $bsdtar -tf $pending)
            if ($LASTEXITCODE -ne 0) { throw "bsdtar 读回校验失败。" }
            $actual = @($entries | ForEach-Object { $_.Replace('\','/') } | Where-Object { $_ -ne "$name/" })
            $expected = @($files | ForEach-Object { "$name/$_" })
            if (Compare-Object $expected $actual -CaseSensitive) { throw "归档清单不匹配。" }
        }
    } finally {
        $ErrorActionPreference = 'Stop'
        Pop-Location
    }
    # 出错时保留上一份已校验的归档。临时文件与目标同卷。
    $hash = Get-MoriFileHash -Path $pending
    if (Test-Path -LiteralPath $archive) {
        [System.IO.File]::Replace($pending, $archive, (Join-Path $stage 'previous.7z'))
    } else {
        [System.IO.File]::Move($pending, $archive)
    }
    Write-Host "[OK] 归档 $archive" -ForegroundColor Green
    Write-Host "SHA256 $hash" -ForegroundColor Green
} finally {
    Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
}
