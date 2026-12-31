# Run from the repository root with PowerShell 7 and the Windows x64 Rust toolchain.
$ErrorActionPreference = 'Stop'
if ((rustc -vV) -notcontains 'host: x86_64-pc-windows-msvc') { throw 'Expected x86_64-pc-windows-msvc' }
cargo build --release --locked --target-dir target
if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
$entries = foreach ($id in @('screenshot','year-progress','disk-space','memory','uptime','utc-clock')) {
    $base = Join-Path $PSScriptRoot "plugins/$id"
    $meta = Get-Content -Raw -LiteralPath "$base/plugin.json" | ConvertFrom-Json -AsHashtable
    if ($meta.id -cne $id -or $meta.version -notmatch '^\d+\.\d+\.\d+$') { throw "Invalid plugin $id" }
    $dir = Join-Path $base $meta.version
    $source = Join-Path $PSScriptRoot "target/release/$id.exe"
    $dest = Join-Path $dir "$id.exe"
    $hash = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash.ToLowerInvariant()
    if (Test-Path -LiteralPath $dest) {
        if ((Get-FileHash -LiteralPath $dest).Hash -ne $hash) { throw "Bump $id version first" }
    } else {
        New-Item -ItemType Directory -Path $dir -Force | Out-Null
        Copy-Item -LiteralPath $source -Destination $dest
    }
    $meta.sha256 = $hash
    $meta.size = (Get-Item -LiteralPath $dest).Length
    $meta
}
[ordered]@{schema=2;plugins=$entries} | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath "$PSScriptRoot/catalog.json" -Encoding utf8NoBOM
