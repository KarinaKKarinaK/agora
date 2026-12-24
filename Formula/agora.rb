class Agora < Formula
  desc "One board for every AI coding agent you run"
  homepage "https://github.com/KarinaKKarinaK/agora"
  version "0.5.0"
  license "Apache-2.0"

  on_macos do
    on_arm do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.5.0/agora-aarch64-apple-darwin.tar.gz"
      sha256 "3ea512a5025c07ed9469a1c8c6ea59ec1698363e68d461a5356ca4e457945172"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.5.0/agora-x86_64-apple-darwin.tar.gz"
      sha256 "55381fc1c8294948f57708619ede774f3aa8f59c3e6d315ea72e461a7c7e7881"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.5.0/agora-aarch64-unknown-linux-musl.tar.gz"
      sha256 "ec39ee58444f0ca6770f6ae07d2e08cf06aa10fddeab7d6882230f1edbdab5b3"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.5.0/agora-x86_64-unknown-linux-musl.tar.gz"
      sha256 "d0da7d385113bdc42aaae2f41cb1036345ab28df83b73442042052d1fd47712f"
    end
  end

  def install
    bin.install "agora"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/agora --version")
  end
end
