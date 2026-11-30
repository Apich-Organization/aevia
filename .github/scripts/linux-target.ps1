$entry = "$PSScriptRoot/prepare-target.py"
$ErrorActionPreference = 'Stop'
if (Get-Command py -ErrorAction SilentlyContinue) {
    & py -3 $entry --signing-fixtures @args
} elseif (Get-Command python -ErrorAction SilentlyContinue) {
    & python $entry --signing-fixtures @args
} else {
    & python3 $entry --signing-fixtures @args
}
exit $LASTEXITCODE
