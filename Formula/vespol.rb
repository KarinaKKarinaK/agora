class Vespol < Formula
  desc "One board for every AI coding agent you run"
  homepage "https://github.com/KarinaKKarinaK/vespol"
  version "0.11.1"
  license "Apache-2.0"

  on_macos do
    on_arm do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.11.1/vespol-aarch64-apple-darwin.tar.gz"
      sha256 "f0dde1c529d049fd6bef9a18144349ef6d502c30756d9f2265f484572780be5b"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.11.1/vespol-x86_64-apple-darwin.tar.gz"
      sha256 "5ceb083e4baf9af4080737787897cbcbbac445e7ebae7ac089e1691d0e28e1a8"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.11.1/vespol-aarch64-unknown-linux-musl.tar.gz"
      sha256 "a1cf398ae21e292ff165e7b9024a4847798d2b9d490f4b3a1ce4bcb0f0e012c0"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.11.1/vespol-x86_64-unknown-linux-musl.tar.gz"
      sha256 "3de0ab4987f4d290dffe124ec10f2fc689df396fb96f9999127cc69e5f8fc8fe"
    end
  end

  def install
    bin.install "vespol"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/vespol --version")
  end
end
