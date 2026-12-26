class Agora < Formula
  desc "One board for every AI coding agent you run"
  homepage "https://github.com/KarinaKKarinaK/agora"
  version "0.7.1"
  license "Apache-2.0"

  on_macos do
    on_arm do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.7.1/agora-aarch64-apple-darwin.tar.gz"
      sha256 "db9f469387b3153d4ba6989a2e394919a09e7467ee458ad9787d2de8e3f3872d"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.7.1/agora-x86_64-apple-darwin.tar.gz"
      sha256 "d01b5531b4e1193a4a9d0a843aa36ff76aff81dd427c850f5483a80c8ca8f45f"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.7.1/agora-aarch64-unknown-linux-musl.tar.gz"
      sha256 "e7cd4d1fae903cc3bc68b0208301ac75c51cb0f0687e8e106d033d71cca789ce"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.7.1/agora-x86_64-unknown-linux-musl.tar.gz"
      sha256 "d3aa6de6a9facee09ef2cba23725ee78f2d3058cdf6ba036af35f4d9105c02e6"
    end
  end

  def install
    bin.install "agora"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/agora --version")
  end
end
