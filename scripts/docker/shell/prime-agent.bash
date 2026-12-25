# Source this file from ~/.bashrc to use the Docker-backed prime-agent.
_PRIME_AGENT_DOCKER_LAUNCHER="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)/prime-agent-docker"

prime-agent() {
    "$_PRIME_AGENT_DOCKER_LAUNCHER" "$@"
}
