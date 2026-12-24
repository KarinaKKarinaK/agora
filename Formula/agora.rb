class Agora < Formula
  desc "One board for every AI coding agent you run"
  homepage "https://github.com/KarinaKKarinaK/agora"
  version "0.6.1"
  license "Apache-2.0"

  on_macos do
    on_arm do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.6.1/agora-aarch64-apple-darwin.tar.gz"
      sha256 "4c0ffadbc974648d42e78cfeb7717e250776344fc1033e3c35f8c442c30f0e18"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.6.1/agora-x86_64-apple-darwin.tar.gz"
      sha256 "c7c9279c55b9f803b833b82fad20a333795854d70e9728bd326b946fc7e78403"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.6.1/agora-aarch64-unknown-linux-musl.tar.gz"
      sha256 "7092043be334d43e7999e399409579b98da917200438414cd5a19954f2e84c8b"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.6.1/agora-x86_64-unknown-linux-musl.tar.gz"
      sha256 "f11b8be546d06eed3b88c8e933f5288cc69a62ceaa30df8e823766eac6c92069"
    end
  end

  def install
    bin.install "agora"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/agora --version")
  end
end
