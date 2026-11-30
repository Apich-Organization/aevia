# Compatibility launcher for registry deployment.
$ErrorActionPreference = 'Stop'
if (Get-Command py -ErrorAction SilentlyContinue) {
    & py -3 "$PSScriptRoot/deploy.py" @args
} elseif (Get-Command python -ErrorAction SilentlyContinue) {
    & python "$PSScriptRoot/deploy.py" @args
} else {
    & python3 "$PSScriptRoot/deploy.py" @args
}
exit $LASTEXITCODE
