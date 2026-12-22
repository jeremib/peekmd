// Builds the macOS app on the Mac mini (the 'ios' agent) and keeps the .dmg
// with the Jenkins build. Installs Rust for the agent's user if it is missing.
pipeline {
    // A workspace path without spaces.
    agent { node { label 'ios'; customWorkspace '/Users/jeremib/jenkins-agent/ws/peekmd-macos' } }

    options {
        disableConcurrentBuilds()
        timeout(time: 30, unit: 'MINUTES')
        buildDiscarder(logRotator(numToKeepStr: '20', artifactNumToKeepStr: '5'))
    }

    environment {
        // Jenkins does not read the shell profile that adds cargo to PATH.
        // The second folder is where Homebrew puts rustup.
        PATH = "/Users/jeremib/.cargo/bin:/opt/homebrew/opt/rustup/bin:${env.PATH}"
        RUSTUP_TOOLCHAIN = 'stable'
    }

    stages {
        stage('Rust') {
            steps {
                sh './scripts/ci-rust.sh'
            }
        }

        stage('Test') {
            steps {
                sh 'cargo fmt --check'
                sh 'cargo clippy --all-targets --locked -- -D warnings'
                sh 'cargo test --locked'
            }
        }

        stage('Package') {
            steps {
                sh './scripts/package-macos.sh'
                archiveArtifacts artifacts: 'dist/*', fingerprint: true
            }
        }
    }
}
