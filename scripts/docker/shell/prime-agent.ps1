# Dot-source this file from your PowerShell profile to use the Docker-backed prime-agent.
$global:PrimeAgentDockerLauncher = Join-Path (Split-Path -Parent $PSScriptRoot) 'prime-agent-docker.ps1'

function global:prime-agent {
    & $global:PrimeAgentDockerLauncher @args
}
