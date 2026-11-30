# Exercise installation, grammar selection, and parser/queries loaded by Helix.
if (-not (Get-Command hx -ErrorAction SilentlyContinue)) {
    [Console]::Error.WriteLine('The Helix smoke test requires hx on PATH.')
    exit 1
}
$entry = "$PSScriptRoot/test_install.py"
$ErrorActionPreference = 'Stop'
if (Get-Command py -ErrorAction SilentlyContinue) {
    & py -3 $entry @args
} elseif (Get-Command python -ErrorAction SilentlyContinue) {
    & python $entry @args
} else {
    & python3 $entry @args
}
exit $LASTEXITCODE
