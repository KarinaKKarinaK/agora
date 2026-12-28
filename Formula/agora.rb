class Agora < Formula
  desc "One board for every AI coding agent you run"
  homepage "https://github.com/KarinaKKarinaK/agora"
  version "0.8.0"
  license "Apache-2.0"

  on_macos do
    on_arm do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.8.0/agora-aarch64-apple-darwin.tar.gz"
      sha256 "db4e496ba5d7138cee4fa55bd2aafd308b28a8b964a68321a1341bfeb5eb47da"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.8.0/agora-x86_64-apple-darwin.tar.gz"
      sha256 "39e4009787912478a7bea4d8e3b7ab0ddd5f4daa514a146529f44d9e619f4f25"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.8.0/agora-aarch64-unknown-linux-musl.tar.gz"
      sha256 "c15b3c8605c61df1bad0f3a6545a4187470cd4874a6e9cd61628f507227d9343"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.8.0/agora-x86_64-unknown-linux-musl.tar.gz"
      sha256 "d53b6307bea10d41d31eae057998006771533db9586aa3e0544c347a42bf4564"
    end
  end

  def install
    bin.install "agora"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/agora --version")
  end
end
