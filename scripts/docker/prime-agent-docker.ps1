# Run prime-agent inside a persistent Docker sandbox container on Windows.
$ErrorActionPreference = 'Continue'

function Fail([string]$Message) {
    [Console]::Error.WriteLine("prime-agent-docker: $Message")
    exit 1
}

if (-not (Get-Command docker -ErrorAction SilentlyContinue)) {
    Fail "docker CLI not found. Install Docker Desktop first."
}
& docker info > $null 2>&1
if ($LASTEXITCODE -ne 0) {
    Fail "Docker daemon is not reachable."
}

if ($env:PRIME_AGENT_DOCKER_IMAGE) {
    $image = $env:PRIME_AGENT_DOCKER_IMAGE
} else {
    $image = 'prime-agent-docker:latest'
}

if ($env:PRIME_AGENT_DOCKER_WORKSPACE) {
    $workspace = $env:PRIME_AGENT_DOCKER_WORKSPACE
} else {
    $workspace = (Get-Location).Path
}
if (-not (Test-Path -LiteralPath $workspace -PathType Container)) {
    Fail "workspace directory does not exist: $workspace"
}
$workspace = (Get-Item -LiteralPath $workspace).FullName
if ($workspace.Length -gt 3) {
    $workspace = $workspace.TrimEnd([char[]]@('\', '/'))
}
$containerWorkspace = '/workspace'

if ($env:PRIME_AGENT_DOCKER_TMP_SIZE) {
    $tmpSize = $env:PRIME_AGENT_DOCKER_TMP_SIZE
} else {
    $tmpSize = '1g'
}

$stateDir = $env:PRIME_AGENT_DOCKER_STATE_DIR
$stateMount = ''
if ($stateDir) {
    if (-not (Test-Path -LiteralPath $stateDir)) {
        New-Item -ItemType Directory -LiteralPath $stateDir -Force | Out-Null
    }
    $stateDir = (Resolve-Path -LiteralPath $stateDir).Path
    if ($stateDir.Length -gt 3) {
        $stateDir = $stateDir.TrimEnd([char[]]@('\', '/'))
    }
    $stateMount = "${stateDir}:/home/prime/.prime/agent"
} else {
    $stateDir = ''
}

if ($env:PRIME_AGENT_DOCKER_NAME) {
    $container = $env:PRIME_AGENT_DOCKER_NAME
} else {
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $digest = $sha.ComputeHash([System.Text.Encoding]::UTF8.GetBytes($workspace.ToLowerInvariant()))
    } finally {
        $sha.Dispose()
    }
    $hashBuilder = New-Object System.Text.StringBuilder
    for ($i = 0; $i -lt 6; $i++) {
        [void]$hashBuilder.Append($digest[$i].ToString('x2'))
    }
    $hash = $hashBuilder.ToString()
    $leaf = Split-Path -Leaf $workspace
    if (-not $leaf) {
        $leaf = 'workspace'
    }
    $leaf = ($leaf -replace '[^A-Za-z0-9_.-]', '-').Trim([char[]]@('-')).ToLowerInvariant()
    if (-not $leaf) {
        $leaf = 'workspace'
    }
    if ($leaf.Length -gt 24) {
        $leaf = $leaf.Substring(0, 24)
    }
    $container = "prime-agent-sbx-$leaf-$hash"
}

& docker image inspect $image > $null 2>&1
if ($LASTEXITCODE -ne 0) {
    Fail "image not found: $image. Build it from the repository root with: docker build -t $image ."
}
$imageId = & docker image inspect -f '{{.Id}}' $image 2>$null
if ($LASTEXITCODE -ne 0 -or -not $imageId) {
    Fail "could not inspect image $image."
}
$imageId = "$imageId".Trim()

$existingStatus = & docker inspect -f '{{.State.Status}}' $container 2>$null
$inspectExit = $LASTEXITCODE
if ($inspectExit -eq 0 -and $existingStatus) {
    $existingImage = & docker inspect -f '{{index .Config.Labels "prime-agent.docker.image"}}' $container 2>$null
    if ($existingImage -and $existingImage -ne '<no value>' -and $existingImage -ne $image) {
        Fail "container $container was created with image $existingImage, not $image. Recreate it with: docker rm -f $container"
    }
    $existingImageId = & docker inspect -f '{{index .Config.Labels "prime-agent.docker.image-id"}}' $container 2>$null
    if (-not $existingImageId -or $existingImageId -eq '<no value>') {
        $existingImageId = ''
    }
    if ($existingImageId -ne $imageId) {
        Fail "container $container was created with image id $(if ($existingImageId) { $existingImageId } else { '<unknown>' }), not $imageId. Recreate it with: docker rm -f $container"
    }
    $existingWorkspace = & docker inspect -f '{{index .Config.Labels "prime-agent.docker.workspace"}}' $container 2>$null
    $existingManaged = & docker inspect -f '{{index .Config.Labels "prime-agent.docker.managed"}}' $container 2>$null
    if ($existingManaged -ne 'true') {
        Fail "container $container is not managed by prime-agent-docker. Use a different name with PRIME_AGENT_DOCKER_NAME or remove it."
    }
    if (-not $existingWorkspace -or $existingWorkspace -eq '<no value>') {
        $existingWorkspace = ''
    }
    if ($existingWorkspace -ne $workspace) {
        Fail "container $container was created for workspace $existingWorkspace, not $workspace. Recreate it with: docker rm -f $container"
    }
    $existingState = & docker inspect -f '{{index .Config.Labels "prime-agent.docker.state-dir"}}' $container 2>$null
    if (-not $existingState -or $existingState -eq '<no value>') {
        $existingState = ''
    }
    if ($existingState -ne $stateDir) {
        Fail "container $container was created with a different state mount. Recreate it with: docker rm -f $container"
    }
    if ($existingStatus -ne 'running') {
        & docker start $container > $null 2>&1
        if ($LASTEXITCODE -ne 0) {
            Fail "failed to start container $container"
        }
    }
} else {
    $runArgs = @(
        'run', '-d', '--name', $container,
        '--label', 'prime-agent.docker.managed=true',
        '--label', "prime-agent.docker.image=$image",
        '--label', "prime-agent.docker.image-id=$imageId",
        '--label', "prime-agent.docker.workspace=$workspace",
        '--label', "prime-agent.docker.state-dir=$stateDir",
        '--hostname', 'prime-agent',
        '--init',
        '--cap-drop=ALL',
        '--security-opt=no-new-privileges',
        '--tmpfs', "/tmp:rw,nosuid,nodev,size=$tmpSize,mode=1777",
        '--workdir', $containerWorkspace
    )
    if ($env:PRIME_AGENT_DOCKER_USER) {
        $runArgs += @('--user', $env:PRIME_AGENT_DOCKER_USER)
    }
    $workspaceMount = "${workspace}:${containerWorkspace}"
    if ($env:PRIME_AGENT_DOCKER_WORKSPACE_RO -eq '1') {
        $workspaceMount += ':ro'
    }
    $runArgs += @('--volume', $workspaceMount)
    if ($stateMount) {
        $runArgs += @('--volume', $stateMount)
    }
    if ($env:PRIME_AGENT_DOCKER_MOUNTS) {
        foreach ($mount in ($env:PRIME_AGENT_DOCKER_MOUNTS -split "`r?`n")) {
            $trimmed = $mount.Trim()
            if (-not $trimmed -or $trimmed.StartsWith('#')) {
                continue
            }
            $runArgs += @('--volume', $trimmed)
        }
    }
    if ($env:PRIME_AGENT_DOCKER_NETWORK) {
        $runArgs += @('--network', $env:PRIME_AGENT_DOCKER_NETWORK)
    }
    $runArgs += @('--entrypoint', '/bin/sleep', $image, 'infinity')
    & docker @runArgs > $null 2>&1
    if ($LASTEXITCODE -ne 0) {
        Fail "failed to start container $container"
    }
}

$execArgs = @('exec', '-i')
if (-not [Console]::IsInputRedirected -and -not [Console]::IsOutputRedirected) {
    $execArgs += '-t'
}
$passthrough = @(
    'TERM',
    'HTTP_PROXY', 'HTTPS_PROXY', 'ALL_PROXY', 'NO_PROXY',
    'http_proxy', 'https_proxy', 'all_proxy', 'no_proxy',
    'SSL_CERT_FILE', 'SSL_CERT_DIR', 'REQUESTS_CA_BUNDLE', 'NODE_EXTRA_CA_CERTS',
    'PRIME_AGENT_MODEL', 'PRIME_AGENT_MODEL_PROVIDER',
    'PRIME_AGENT_INFERENCE_API_BASE_URL', 'PRIME_AGENT_INFERENCE_FRONTEND_URL',
    'PRIME_AGENT_DOWNLOAD_BASE_URL', 'PRIME_AGENT_ALLOW_HTTP',
    'PRIME_AGENT_TELEMETRY', 'PRIME_AGENT_TELEMETRY_ORIGIN',
    'PRIME_AGENT_RELEASE_CHANNEL',
    'PRIME_AGENT_TRACES_API_KEY', 'PRIME_AGENT_TRACES_BASE_URL',
    'PRIME_AGENT_TRACES_PROVIDER_ID', 'PRIME_AGENT_TRACES_PROVIDER_NAME',
    'PRIME_AGENT_WEBSEARCH_PROVIDER',
    'PRIME_API_KEY',
    'ANTHROPIC_API_KEY', 'ANTHROPIC_OAUTH_TOKEN',
    'OPENAI_API_KEY',
    'GEMINI_API_KEY', 'GEMINI_ACCESS_TOKEN',
    'AZURE_OPENAI_API_KEY',
    'DEEPSEEK_API_KEY',
    'GOOGLE_CLOUD_API_KEY',
    'GROQ_API_KEY',
    'CEREBRAS_API_KEY',
    'XAI_API_KEY',
    'OPENROUTER_API_KEY',
    'AI_GATEWAY_API_KEY',
    'ZAI_API_KEY',
    'MISTRAL_API_KEY',
    'MINIMAX_API_KEY', 'MINIMAX_CN_API_KEY',
    'MOONSHOT_API_KEY',
    'HF_TOKEN',
    'FIREWORKS_API_KEY',
    'OPENCODE_API_KEY',
    'KIMI_API_KEY',
    'CLOUDFLARE_API_KEY',
    'XIAOMI_API_KEY',
    'XIAOMI_TOKEN_PLAN_CN_API_KEY',
    'XIAOMI_TOKEN_PLAN_AMS_API_KEY',
    'XIAOMI_TOKEN_PLAN_SGP_API_KEY',
    'COPILOT_GITHUB_TOKEN', 'GH_TOKEN', 'GITHUB_TOKEN'
)
foreach ($name in $passthrough) {
    $value = [Environment]::GetEnvironmentVariable($name)
    if ($null -ne $value -and $value -ne '') {
        $execArgs += @('-e', "$name=$value")
    }
}
$execArgs += @('-w', $containerWorkspace, $container, '/opt/prime-agent/prime-agent')
if ($args.Count -gt 0) {
    $execArgs += $args
}
& docker @execArgs
exit $LASTEXITCODE
