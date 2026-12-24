class Agora < Formula
  desc "One board for every AI coding agent you run"
  homepage "https://github.com/KarinaKKarinaK/agora"
  version "0.6.0"
  license "Apache-2.0"

  on_macos do
    on_arm do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.6.0/agora-aarch64-apple-darwin.tar.gz"
      sha256 "c61d81ff0a9631d9408f75333fd8016e3a9bea16b18d082222582101987670ae"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.6.0/agora-x86_64-apple-darwin.tar.gz"
      sha256 "57147ef5fe32f734e0e0e373c2b9993d9220f9829a34e28a42e67223df52f22e"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.6.0/agora-aarch64-unknown-linux-musl.tar.gz"
      sha256 "bca7572d003936ee984c5504bfa45ef3abdac04de0f3ffb32449d1c4c0ce9644"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.6.0/agora-x86_64-unknown-linux-musl.tar.gz"
      sha256 "9053b00f29ca601fdb96b5b7d696289023a1b325581f2d0d5bdace0d4b5b3e43"
    end
  end

  def install
    bin.install "agora"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/agora --version")
  end
end
