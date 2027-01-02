class Vespol < Formula
  desc "One board for every AI coding agent you run"
  homepage "https://github.com/KarinaKKarinaK/vespol"
  version "0.14.0"
  license "Apache-2.0"

  on_macos do
    on_arm do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.14.0/vespol-aarch64-apple-darwin.tar.gz"
      sha256 "034345cf176507bd6ca56a0dbb782d8b5410b3bacfe8b0df91e5aac51fab8a0f"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.14.0/vespol-x86_64-apple-darwin.tar.gz"
      sha256 "7fbc1041958e05047dd9709488be095353a30fd03c70b2c680eb7b919ded91d1"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.14.0/vespol-aarch64-unknown-linux-musl.tar.gz"
      sha256 "f3a5abcf4f77e9a25b2359cff12e54401aa0dcc6f7bd42ff9a6daf40683ca8ba"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.14.0/vespol-x86_64-unknown-linux-musl.tar.gz"
      sha256 "52ceaba326e3a314c61f2b6d2ae264dbada958848115c8b74bf233a881f5b6ca"
    end
  end

  def install
    bin.install "vespol"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/vespol --version")
  end
end
