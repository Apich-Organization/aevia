# Compatibility launcher for the Bazel development stack.
$ErrorActionPreference = 'Stop'

if ($args.Count -eq 0 -or $args[0] -notin @('up', 'down', 'reset', 'run')) {
    [Console]::Error.WriteLine('usage: dev.ps1 {up|down|reset|run}')
    exit 2
}

$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
Push-Location $root
try {
    & bazel run //:platform_dev '--' @args
    exit $LASTEXITCODE
} finally {
    Pop-Location
}
