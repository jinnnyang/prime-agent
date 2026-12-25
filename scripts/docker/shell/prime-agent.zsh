# Source this file from ~/.zshrc to use the Docker-backed prime-agent.
_PRIME_AGENT_DOCKER_LAUNCHER="${${(%):-%x}:A:h}/../prime-agent-docker"
_PRIME_AGENT_DOCKER_LAUNCHER="${_PRIME_AGENT_DOCKER_LAUNCHER:A}"

prime-agent() {
    "$_PRIME_AGENT_DOCKER_LAUNCHER" "$@"
}
