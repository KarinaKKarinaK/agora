class Vespol < Formula
  desc "One board for every AI coding agent you run"
  homepage "https://github.com/KarinaKKarinaK/vespol"
  version "0.10.0"
  license "Apache-2.0"

  on_macos do
    on_arm do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.10.0/vespol-aarch64-apple-darwin.tar.gz"
      sha256 "ff65b11b032101dd34b13e71ba1a6ea1cbe7d5bf6a25f2631379ae37aa983656"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.10.0/vespol-x86_64-apple-darwin.tar.gz"
      sha256 "010ef538c336797e6b945e0cad1cbb9745fb2ec60f2194a6f8e1bbd39bf63c70"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.10.0/vespol-aarch64-unknown-linux-musl.tar.gz"
      sha256 "55eb5c291bb07c97eef7723d657926ce74c46cbcdc3a729b7e27b47095e8bd5e"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.10.0/vespol-x86_64-unknown-linux-musl.tar.gz"
      sha256 "596ab078a2561480df58dd7f06a4fc1c44576b36cf5f39c334d11807087cbce6"
    end
  end

  def install
    bin.install "vespol"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/vespol --version")
  end
end
