class Vespol < Formula
  desc "One board for every AI coding agent you run"
  homepage "https://github.com/KarinaKKarinaK/vespol"
  version "0.12.1"
  license "Apache-2.0"

  on_macos do
    on_arm do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.12.1/vespol-aarch64-apple-darwin.tar.gz"
      sha256 "291098465323fc5e1d5021ff82f084f93010d86c2e60b2b46bd695da6a995b7d"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.12.1/vespol-x86_64-apple-darwin.tar.gz"
      sha256 "3d6cc9df60ddbcad49f3f9cddcc45c62c35f4f1ca01febdae46aea0515c4ea66"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.12.1/vespol-aarch64-unknown-linux-musl.tar.gz"
      sha256 "a5e5ded71af09b4992b3609f5497bc0139093f7d78fe488333eed77d1b62e80a"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.12.1/vespol-x86_64-unknown-linux-musl.tar.gz"
      sha256 "05233b5bffc365ad0d5712f88dbeea17ec0bf1fed7e81181e52799a66c9cd36a"
    end
  end

  def install
    bin.install "vespol"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/vespol --version")
  end
end
