class Vespol < Formula
  desc "One board for every AI coding agent you run"
  homepage "https://github.com/KarinaKKarinaK/vespol"
  version "0.12.0"
  license "Apache-2.0"

  on_macos do
    on_arm do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.12.0/vespol-aarch64-apple-darwin.tar.gz"
      sha256 "9a29af775365288ab2931e8b72e316426c273c11c3f1f1cde9c51cf607281d7f"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.12.0/vespol-x86_64-apple-darwin.tar.gz"
      sha256 "71e8c6a5537572abf2025a0b1d4bcc0933e316b5f938eb38a633d8c767c3353c"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.12.0/vespol-aarch64-unknown-linux-musl.tar.gz"
      sha256 "2bfe71198ea5c600905280556b856ae3b850fe9cde4ac86eecfd082e900dae0b"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.12.0/vespol-x86_64-unknown-linux-musl.tar.gz"
      sha256 "a38c4b92b72e8107627520e4a5379fcf783965012c2205d76d0660faeb6429cc"
    end
  end

  def install
    bin.install "vespol"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/vespol --version")
  end
end
