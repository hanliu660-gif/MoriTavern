# 供 Windows 构建、命令行、图形启动器及打包共用。普通点加载只定义函数。
param([switch]$ResolveDesktop)

function Get-MoriPortableLayout {
    param([Parameter(Mandatory = $true)][string]$Root)
    $source = Get-Content -LiteralPath (Join-Path $Root 'package.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    $version = $source.version
    if ($version -isnot [string] -or $version -cnotmatch '\A[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?\z') {
        throw "根 package.json 中的版本号无效。"
    }
    $dist = Join-Path $Root 'dist'
    $directory = Join-Path $dist "MoriTavern-portable-$version"
    return [pscustomobject]@{
        Version   = $version
        Directory = $directory
        Exe       = Join-Path $directory 'MoriTavern.exe'
        ServerExe = Join-Path $dist 'mori-server.exe'
    }
}

# 与 build.ps1 共用输入指纹，避免单独构建和复用前端时使用不同规则。
function Get-WebSourceHash {
    param([Parameter(Mandatory = $true)][string]$RootPath)
    $files = foreach ($relative in @('web/src', 'web/public', 'examples/mori', 'web/index.html', 'web/vite.config.ts', 'web/tsconfig.json', 'web/package.json', 'package-lock.json')) {
        $path = Join-Path $RootPath $relative
        if (Test-Path -LiteralPath $path -PathType Container) {
            Get-ChildItem -LiteralPath $path -Recurse -File -ErrorAction Stop
        } elseif (Test-Path -LiteralPath $path -PathType Leaf) {
            Get-Item -LiteralPath $path -ErrorAction Stop
        }
    }
    $sb = New-Object System.Text.StringBuilder
    foreach ($file in ($files | Sort-Object FullName)) {
        $rel = $file.FullName.Substring($RootPath.Length).Replace('\', '/')
        $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $file.FullName -ErrorAction Stop).Hash
        [void]$sb.Append($rel).Append(':').Append($hash).Append([char]10)
    }
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $bytes = [System.Text.Encoding]::UTF8.GetBytes($sb.ToString())
        return ([BitConverter]::ToString($sha.ComputeHash($bytes))).Replace('-', '').ToLowerInvariant()
    } finally {
        $sha.Dispose()
    }
}

function Get-MoriFileHash {
    param([Parameter(Mandatory = $true)][string]$Path)
    $file = Get-Item -LiteralPath $Path -Force -ErrorAction Stop
    if ($file.PSIsContainer -or $file.Length -eq 0 -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "产物不完整或为链接，请重新构建。"
    }
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256 -ErrorAction Stop).Hash.ToLowerInvariant()
}

function New-MoriBuildStamp {
    param(
        [Parameter(Mandatory = $true)][string]$Root,
        [Parameter(Mandatory = $true)][string]$ExePath,
        [string]$ExpectedDistHash = ''
    )
    $layout = Get-MoriPortableLayout -Root $Root
    $stamp = [ordered]@{
        version    = $layout.Version
        build_time = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
        dist_hash  = Get-KedaiDistHash -Root $Root
        executable = [IO.Path]::GetFileName($ExePath)
        exe_sha256 = Get-MoriFileHash -Path $ExePath
    }
    if ($ExpectedDistHash -and $ExpectedDistHash -cne $stamp.dist_hash) {
        throw "编译期间前端产物发生变化，请重新构建。"
    }
    if ($stamp.executable -ceq 'MoriTavern.exe') {
        $directory = Split-Path -Parent $ExePath
        $stamp['license_sha256'] = Get-MoriFileHash -Path (Join-Path $directory 'LICENSE.txt')
        $stamp['readme_sha256'] = Get-MoriFileHash -Path (Join-Path $directory 'README.txt')
    }
    $sidecar = "$ExePath.build.json"
    [IO.File]::WriteAllText($sidecar, ($stamp | ConvertTo-Json -Compress), (New-Object System.Text.UTF8Encoding $false))
    return $sidecar
}

function Assert-MoriArtifact {
    param(
        [Parameter(Mandatory = $true)][string]$Root,
        [Parameter(Mandatory = $true)][string]$ExePath,
        [switch]$CheckSources
    )
    $layout = Get-MoriPortableLayout -Root $Root
    $sidecar = "$ExePath.build.json"
    $leaf = [IO.Path]::GetFileName($ExePath)
    $directory = Split-Path -Parent $ExePath
    if ($leaf -ceq 'MoriTavern.exe') {
        if ((Split-Path -Leaf $directory) -cne (Split-Path -Leaf $layout.Directory)) {
            throw "便携版目录与当前版本不匹配。"
        }
    } elseif ($ExePath -cne $layout.ServerExe) {
        throw "仅允许当前版本的森屿桌面程序或独立服务。"
    }
    if ((Get-Item -LiteralPath $directory -Force -ErrorAction Stop).Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw "构建目录不能是链接。"
    }
    $null = Get-MoriFileHash -Path $sidecar
    $stamp = Get-Content -LiteralPath $sidecar -Raw -Encoding UTF8 -ErrorAction Stop | ConvertFrom-Json -ErrorAction Stop
    if ($stamp -isnot [pscustomobject] -or $stamp.version -isnot [string] -or $stamp.version -cne $layout.Version -or
        $stamp.executable -isnot [string] -or $stamp.executable -cne $leaf -or
        $stamp.exe_sha256 -isnot [string] -or $stamp.exe_sha256 -cne (Get-MoriFileHash -Path $ExePath)) {
        throw "程序或版本与构建指纹不一致，请重新构建。"
    }
    if ($leaf -ceq 'MoriTavern.exe' -and (
        $stamp.license_sha256 -isnot [string] -or $stamp.license_sha256 -cne (Get-MoriFileHash -Path (Join-Path $directory 'LICENSE.txt')) -or
        $stamp.readme_sha256 -isnot [string] -or $stamp.readme_sha256 -cne (Get-MoriFileHash -Path (Join-Path $directory 'README.txt')))) {
        throw "便携版的说明文件或许可与本次构建不匹配。"
    }
    if (-not (Test-Path -LiteralPath (Join-Path $Root 'web/dist/index.html') -PathType Leaf) -or
        $stamp.dist_hash -isnot [string] -or $stamp.dist_hash -cne (Get-KedaiDistHash -Root $Root)) {
        throw "当前前端与构建指纹不一致，请重新构建。"
    }
    if ($CheckSources) {
        $cutoff = (Get-Item -LiteralPath $sidecar).LastWriteTimeUtc
        $inputs = @(
            'package.json', 'Cargo.toml', 'Cargo.lock', 'web/src', 'web/public', 'examples/mori', 'web/index.html',
            'web/vite.config.ts', 'web/tsconfig.json', 'web/package.json', 'crates', 'server-rs/src',
            'server-rs/Cargo.toml', 'server-rs/build.rs', 'build.ps1', 'tools/Write-BuildStamp.ps1',
            'launcher/src/Portable.ps1'
        )
        if ($leaf -ceq 'MoriTavern.exe') {
            $inputs += @('src-tauri/src','src-tauri/Cargo.toml','src-tauri/build.rs','src-tauri/tauri.conf.json','tools/build-portable.ps1','LICENSE')
        }
        foreach ($inputPath in $inputs) {
            $path = Join-Path $Root $inputPath
            if (-not (Test-Path -LiteralPath $path)) { continue }
            $changed = Get-ChildItem -LiteralPath $path -Recurse -File -ErrorAction Stop |
                Where-Object { $_.LastWriteTimeUtc -gt $cutoff } | Select-Object -First 1
            if ($changed) { throw "源码已更新，请重新构建。" }
        }
    }
}

# 图形启动器只接收已校验的 ASCII 版本号，项目目录由它通过原生 Windows 路径传递。
if ($ResolveDesktop) {
    $ErrorActionPreference = 'Stop'
    $project = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
    . (Join-Path $project 'tools/Write-BuildStamp.ps1')
    $layout = Get-MoriPortableLayout -Root $project
    Assert-MoriArtifact -Root $project -ExePath $layout.Exe -CheckSources
    Write-Output $layout.Version
}
