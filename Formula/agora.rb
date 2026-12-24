class Agora < Formula
  desc "One board for every AI coding agent you run"
  homepage "https://github.com/KarinaKKarinaK/agora"
  version "0.7.0"
  license "Apache-2.0"

  on_macos do
    on_arm do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.7.0/agora-aarch64-apple-darwin.tar.gz"
      sha256 "a358e846985be1ee2a974dd57c0db0d9fa26ab534d9cb34dc2ff5761b3a0c7ce"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.7.0/agora-x86_64-apple-darwin.tar.gz"
      sha256 "56afde0eeff97d084ce94090df12ee28f38834e51b28b177b6a24cc174db4c4b"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.7.0/agora-aarch64-unknown-linux-musl.tar.gz"
      sha256 "d4b2efd2e886ff65c54dd790919e6a74cb6370e6acfaef964cff0f935478dfe3"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.7.0/agora-x86_64-unknown-linux-musl.tar.gz"
      sha256 "bf54455fe144dc561d5a5a5fa4d0ccd6623d58ccd6caa27abe333e7cd39c203c"
    end
  end

  def install
    bin.install "agora"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/agora --version")
  end
end
