class Agora < Formula
  desc "One board for every AI coding agent you run"
  homepage "https://github.com/KarinaKKarinaK/agora"
  version "0.9.1"
  license "Apache-2.0"

  on_macos do
    on_arm do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.9.1/agora-aarch64-apple-darwin.tar.gz"
      sha256 "2e826ce8c86937c2012413f6cbeeb30e29008fba2fe7082d2d320db8a888b0eb"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.9.1/agora-x86_64-apple-darwin.tar.gz"
      sha256 "6a69c3edab167e2c7640c43c149d0dcc5ddabad0fd41b53af736b6c69609b8a2"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.9.1/agora-aarch64-unknown-linux-musl.tar.gz"
      sha256 "dd1f0e59480bdbd5a9d57bf435f470105285e02b7c1b311ec93727fb406dfc5a"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/agora/releases/download/v0.9.1/agora-x86_64-unknown-linux-musl.tar.gz"
      sha256 "9ba9e169024d3824d411a01ff3726af7f15be92e9ad2be2d78b996b0d226383a"
    end
  end

  def install
    bin.install "agora"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/agora --version")
  end
end
