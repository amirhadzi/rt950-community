param(
    [ValidateRange(1, 65535)]
    [int]$Port = 8765
)

$serverPath = Join-Path $PSScriptRoot 'serve.py'
$python = Get-Command python -CommandType Application -ErrorAction SilentlyContinue
if ($python) {
    & $python.Source $serverPath --port $Port
    exit $LASTEXITCODE
}

$pythonLauncher = Get-Command py -CommandType Application -ErrorAction SilentlyContinue
if ($pythonLauncher) {
    & $pythonLauncher.Source -3 $serverPath --port $Port
    exit $LASTEXITCODE
}

throw 'Python 3 is required to serve the remote console.'
