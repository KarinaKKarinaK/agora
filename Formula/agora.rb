class Agora < Formula
  desc "One board for every AI coding agent you run"
  homepage "https://github.com/KarinaKKarinaK/agora"
  version "0.9.0"
  license "Apache-2.0"

  on_macos do
    on_arm do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.9.0/agora-aarch64-apple-darwin.tar.gz"
      sha256 "32bff00bb58417d81006ed462027b85c1aeb5185eb10c56f01d4d2d7dcd5935a"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.9.0/agora-x86_64-apple-darwin.tar.gz"
      sha256 "be052fa92dce533d2ae96d6cc3f1721b6a6c046bd67716a1ca96824894213dd4"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.9.0/agora-aarch64-unknown-linux-musl.tar.gz"
      sha256 "4be837587e18c30234a3eaa154225c13513557c11edb6cea2b326d073289a596"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.9.0/agora-x86_64-unknown-linux-musl.tar.gz"
      sha256 "93d9b5a739fd9c9d02d83071d4e83957dbbd187bb51e08da7403ab6567916db8"
    end
  end

  def install
    bin.install "agora"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/agora --version")
  end
end
