# Source this file from config.fish to use the Docker-backed prime-agent.
set -g _prime_agent_docker_root (dirname (dirname (status --current-filename)))
set -g _prime_agent_docker_launcher "$_prime_agent_docker_root/prime-agent-docker"
if command -q realpath
    set -g _prime_agent_docker_launcher (realpath "$_prime_agent_docker_launcher")
end

function prime-agent --wraps "$_prime_agent_docker_launcher"
    "$_prime_agent_docker_launcher" $argv
end
