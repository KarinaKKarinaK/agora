class Vespol < Formula
  desc "One board for every AI coding agent you run"
  homepage "https://github.com/KarinaKKarinaK/vespol"
  version "0.11.0"
  license "Apache-2.0"

  on_macos do
    on_arm do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.11.0/vespol-aarch64-apple-darwin.tar.gz"
      sha256 "c59ff8d0bab58c2cbd2c1922b1d80a3e03dc28fe480e61d6ff2c24d48695c340"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.11.0/vespol-x86_64-apple-darwin.tar.gz"
      sha256 "ccde5ffa1ccf8141602414bf1f2d3e066ceb21c129439043911ba3ff4c9f68b7"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.11.0/vespol-aarch64-unknown-linux-musl.tar.gz"
      sha256 "bc504369f33f472c77d69231b98263da2a5f14562010f6c78f0cb8399a0234f2"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.11.0/vespol-x86_64-unknown-linux-musl.tar.gz"
      sha256 "ddb214f7c6df86e9539f54748efd3cfae62c18edd8341e33738af18d38a1caac"
    end
  end

  def install
    bin.install "vespol"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/vespol --version")
  end
end
