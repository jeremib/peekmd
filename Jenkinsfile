// Builds the macOS app on the Mac mini (the 'ios' agent) and keeps the .dmg
// with the Jenkins build. Needs rustup installed for the agent's user.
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
        PATH = "${env.HOME}/.cargo/bin:${env.PATH}"
    }

    stages {
        stage('Test') {
            steps {
                sh 'rustup component add clippy rustfmt'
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
