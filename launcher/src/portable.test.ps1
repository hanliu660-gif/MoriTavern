# Isolated fixture only. The dummy programs are text and the launcher is only used with -DryRun.
param([Parameter(Mandatory = $true)][string]$SevenZip)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$fixture = [System.IO.Path]::GetFullPath((Join-Path ([System.IO.Path]::GetTempPath()) ("森屿 测试 " + [guid]::NewGuid().ToString('N'))))
function Assert-Check([bool]$Test, [string]$Name) {
    if (-not $Test) { throw "FAIL $Name" }
    Write-Host "PASS $Name"
}
function Expect-Rejection([scriptblock]$Action, [string]$Name) {
    $rejected = $false
    try { & $Action | Out-Null } catch { $rejected = $true }
    Assert-Check $rejected $Name
}
function Put-Text([string]$Name, [string]$Text) {
    [System.IO.Directory]::CreateDirectory((Split-Path -Parent $Name)) | Out-Null
    [System.IO.File]::WriteAllText($Name, $Text)
}
function Set-Version([string]$Version) {
    Put-Text (Join-Path $fixture 'package.json') (@{ name = 'fixture'; version = $Version } | ConvertTo-Json)
}
function Run-Child([string]$Relative, [string[]]$Options) {
    $hostExe = (Get-Process -Id $PID).Path
    $saved = $ErrorActionPreference
    try {
        $ErrorActionPreference = 'Continue'
        $messages = & $hostExe -NoProfile -NonInteractive -File (Join-Path $fixture $Relative) @Options 2>&1
        return @{ Code = $LASTEXITCODE; Text = $messages -join ' ' }
    } finally {
        $ErrorActionPreference = $saved
    }
}
try {
    foreach ($rel in @('tools/Write-BuildStamp.ps1','tools/pack-7z.ps1','tools/build-portable.ps1','start.ps1','launcher/src/Portable.ps1')) {
        $to = Join-Path $fixture $rel
        [System.IO.Directory]::CreateDirectory((Split-Path -Parent $to)) | Out-Null
        if (Test-Path -LiteralPath (Join-Path $repo $rel)) { Copy-Item -LiteralPath (Join-Path $repo $rel) -Destination $to }
    }
    Assert-Check (Test-Path -LiteralPath (Join-Path $fixture 'launcher/src/Portable.ps1')) 'shared-check'
    . (Join-Path $fixture 'tools/Write-BuildStamp.ps1')
    . (Join-Path $fixture 'launcher/src/Portable.ps1')
    Put-Text (Join-Path $fixture 'web/dist/index.html') 'current page'
    Put-Text (Join-Path $fixture 'data/fixture.txt') 'keep'
    Put-Text (Join-Path $fixture 'dist/Kedai-portable/Kedai.exe') 'legacy'
    Put-Text (Join-Path $fixture 'dist/MoriTavern-portable/MoriTavern.exe') 'unversioned'
    Put-Text (Join-Path $fixture 'dist/MoriTavern-portable-0.5.4/MoriTavern.exe') 'other release'
    Put-Text (Join-Path $fixture 'server-rs/target/debug/mori-server.exe') 'debug'
    Put-Text (Join-Path $fixture 'build.ps1') 'throw "DryRun attempted to build"'
    Set-Version '../old'
    Expect-Rejection { Get-MoriPortableLayout -Root $fixture } 'invalid-version'
    Set-Version '0.5.5'
    $layout = Get-MoriPortableLayout -Root $fixture
    $expected = Join-Path $fixture 'dist/MoriTavern-portable-0.5.5/MoriTavern.exe'
    Assert-Check ($layout.Exe -ceq $expected) 'unicode-spaces-version'
    $probe = Run-Child 'launcher/src/Portable.ps1' @('-ResolveDesktop')
    Assert-Check ($probe.Code -ne 0) 'legacy-only-rejected'
    $probe = Run-Child 'start.ps1' @('-DryRun','-Portable')
    Assert-Check ($probe.Code -eq 0 -and $probe.Text.Contains('needBuild=True') -and $probe.Text.Contains('MoriTavern-portable-0.5.5')) 'dry-run-missing'
    Put-Text $layout.Exe 'portable fixture'
    Put-Text (Join-Path $layout.Directory 'LICENSE.txt') 'fixture license'
    Put-Text (Join-Path $layout.Directory 'README.txt') 'fixture readme'
    Expect-Rejection { Assert-MoriArtifact -Root $fixture -ExePath $layout.Exe } 'no-stamp'
    $stamp = New-MoriBuildStamp -Root $fixture -ExePath $layout.Exe
    Assert-MoriArtifact -Root $fixture -ExePath $layout.Exe
    $probe = Run-Child 'launcher/src/Portable.ps1' @('-ResolveDesktop')
    Assert-Check ($probe.Code -eq 0 -and $probe.Text.Trim() -ceq '0.5.5') 'gui-version-resolved'
    $probe = Run-Child 'start.ps1' @('-DryRun','-Portable')
    Assert-Check ($probe.Code -eq 0 -and $probe.Text.Contains('needBuild=False') -and $probe.Text.Contains('MoriTavern-portable-0.5.5')) 'dry-run-desktop'
    $probe = Run-Child 'start.ps1' @('-DryRun')
    Assert-Check ($probe.Code -eq 0 -and $probe.Text.Contains('needBuild=True') -and -not $probe.Text.Contains('target/debug')) 'debug-not-selected'
    Put-Text $layout.ServerExe 'preview fixture'
    $null = New-MoriBuildStamp -Root $fixture -ExePath $layout.ServerExe
    $probe = Run-Child 'start.ps1' @('-DryRun')
    Assert-Check ($probe.Code -eq 0 -and $probe.Text.Contains('needBuild=False') -and $probe.Text.Contains('mori-server.exe')) 'preview-selected'
    Remove-Item -LiteralPath $layout.ServerExe
    Put-Text $layout.Exe 'replaced'
    Expect-Rejection { Assert-MoriArtifact -Root $fixture -ExePath $layout.Exe } 'changed-executable'
    Put-Text $layout.Exe 'portable fixture'
    Put-Text (Join-Path $fixture 'web/dist/index.html') 'new page'
    Expect-Rejection { Assert-MoriArtifact -Root $fixture -ExePath $layout.Exe } 'changed-frontend'
    Put-Text (Join-Path $fixture 'web/dist/index.html') 'current page'
    Set-Version '0.5.6'
    Expect-Rejection { Assert-MoriArtifact -Root $fixture -ExePath $layout.Exe } 'changed-version'
    Set-Version '0.5.5'
    [IO.File]::SetLastWriteTimeUtc((Join-Path $fixture 'package.json'), [DateTime]::UtcNow.AddMinutes(1))
    Expect-Rejection { Assert-MoriArtifact -Root $fixture -ExePath $layout.Exe -CheckSources } 'modified-source'
    [IO.File]::SetLastWriteTimeUtc((Join-Path $fixture 'package.json'), [DateTime]::UtcNow.AddMinutes(-1))
    foreach ($junk in @('MoriTavern.old.exe','MoriTavern.old.1.exe','data/fictional.db','notes.txt')) {
        Put-Text (Join-Path $layout.Directory $junk) 'unrelated'
    }
    $archive = Join-Path $fixture 'dist/MoriTavern-v0.5.5-win64-portable.7z'
    $probe = Run-Child 'tools/pack-7z.ps1' @('-SevenZip',$SevenZip)
    Assert-Check ($probe.Code -eq 0 -and (Test-Path -LiteralPath $archive)) 'pack-without-server'
    $out = Join-Path $fixture 'extract'
    & $SevenZip x -y "-o$out" $archive > $null
    Assert-Check ($LASTEXITCODE -eq 0) 'extract-verified'
    $actual = @(Get-ChildItem -LiteralPath $out -Recurse -File)
    $files = @('LICENSE.txt','MoriTavern.exe','MoriTavern.exe.build.json','README.txt')
    Assert-Check ($actual.Count -eq 4 -and -not (Compare-Object $files $actual.Name)) 'archive-allowlist'
    Assert-Check (@($actual | Where-Object { $_.Directory.Name -ne 'MoriTavern-portable-0.5.5' }).Count -eq 0) 'archive-folder'
    $probe = Run-Child 'tools/pack-7z.ps1' @('-SevenZip',$SevenZip)
    Assert-Check ($probe.Code -eq 0 -and (Test-Path -LiteralPath $archive)) 'replace-valid-archive'
    $original = (Get-FileHash -LiteralPath $archive).Hash
    Put-Text $stamp '{}'
    $probe = Run-Child 'tools/pack-7z.ps1' @('-SevenZip',$SevenZip)
    Assert-Check ($probe.Code -ne 0 -and (Get-FileHash -LiteralPath $archive).Hash -eq $original) 'bad-stamp-no-overwrite'
    # Run the actual assembly twice in isolation, with Cargo replaced by a function that writes only inert text.
    $previousTarget = $env:CARGO_TARGET_DIR
    $previousComSpec = $env:ComSpec
    $env:CARGO_TARGET_DIR = Join-Path $fixture '目标 缓存'
    $env:ComSpec = 'Invoke-MoriFixtureCargo'
    function Invoke-MoriFixtureCargo {
        if ($args[-1] -notmatch 'cargo build --profile dist --bin mori-portable') { throw "FAIL unexpected-build" }
        Put-Text (Join-Path $env:CARGO_TARGET_DIR 'dist/mori-portable.exe') 'simulated assembly'
        $global:LASTEXITCODE = 0
    }
    Put-Text (Join-Path $fixture 'LICENSE') 'fixture license'
    function npm {
        if (($args -join ' ') -ne 'run build -w web') { throw 'FAIL unexpected-npm' }
        Put-Text (Join-Path $fixture 'web/dist/index.html') 'simulated current UI'
        $global:LASTEXITCODE = 0
    }
    Put-Text (Join-Path $fixture 'web/src/example.ts') 'fixture source'
    [System.IO.Directory]::CreateDirectory((Join-Path $fixture 'node_modules')) | Out-Null
    try {
        $assemble = Join-Path $fixture 'tools/build-portable.ps1'
        Expect-Rejection { & $assemble -NoWeb -Dist -KeepTarget *> $null } 'no-web-without-fingerprints'
        & $assemble -Dist -KeepTarget *> $null
        $src = Get-Content -LiteralPath (Join-Path $fixture 'web/.build-src-hash') -Raw
        $web = Get-Content -LiteralPath (Join-Path $fixture 'web/.build-dist-hash') -Raw
        Assert-Check ($src.Trim() -ceq (Get-WebSourceHash -RootPath $fixture) -and $web.Trim() -ceq (Get-KedaiDistHash -Root $fixture)) 'direct-build-stamps'
        Put-Text (Join-Path $fixture 'web/dist/index.html') 'legacy UI'
        Expect-Rejection { & $assemble -NoWeb -Dist -KeepTarget *> $null } 'no-web-wrong-frontend'
        Put-Text (Join-Path $fixture 'web/dist/index.html') 'simulated current UI'
        Put-Text (Join-Path $fixture 'web/src/example.ts') 'changed source'
        Expect-Rejection { & $assemble -NoWeb -Dist -KeepTarget *> $null } 'no-web-changed-source'
        & $assemble -Dist -KeepTarget *> $null
        & $assemble -NoWeb -Dist -KeepTarget *> $null
        Assert-MoriArtifact -Root $fixture -ExePath $layout.Exe -CheckSources
        Assert-Check ([IO.File]::ReadAllText($layout.Exe) -ceq 'simulated assembly') 'versioned-build-output'
        Put-Text (Join-Path $layout.Directory 'MoriTavern.old.notes') 'keep metadata'
        & (Join-Path $fixture 'tools/build-portable.ps1') -NoWeb -Dist -KeepTarget *> $null
        Assert-MoriArtifact -Root $fixture -ExePath $layout.Exe -CheckSources
        Assert-Check ([IO.File]::ReadAllText((Join-Path $layout.Directory 'MoriTavern.old.notes')) -ceq 'keep metadata') 'preserve-unrelated-files'
        Assert-Check ([IO.File]::ReadAllText((Join-Path $fixture 'dist/Kedai-portable/Kedai.exe')) -ceq 'legacy') 'legacy-not-modified'
    } finally {
        $env:CARGO_TARGET_DIR = $previousTarget
        $env:ComSpec = $previousComSpec
    }
    Assert-Check ([System.IO.File]::ReadAllText((Join-Path $fixture 'data/fixture.txt')) -ceq 'keep') 'fixture-data-untouched'
} finally {
    if (Test-Path -LiteralPath $fixture) { Remove-Item -LiteralPath $fixture -Force -Recurse }
}
