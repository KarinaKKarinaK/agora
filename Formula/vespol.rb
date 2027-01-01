class Vespol < Formula
  desc "One board for every AI coding agent you run"
  homepage "https://github.com/KarinaKKarinaK/vespol"
  version "0.13.0"
  license "Apache-2.0"

  on_macos do
    on_arm do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.13.0/vespol-aarch64-apple-darwin.tar.gz"
      sha256 "15ee84ce08eb549870844f66b2429de323b7e69f5068f5ac768ad4dd64edf536"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.13.0/vespol-x86_64-apple-darwin.tar.gz"
      sha256 "28c7544f896927ed3795852aa8e258d72b14015ee28c23ac02a8cb07bf802859"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.13.0/vespol-aarch64-unknown-linux-musl.tar.gz"
      sha256 "588d028011661ed0c430f2e5f4876c6b4d9e9c26499a4de851c9d3b28754c4ee"
    end
    on_intel do
      url "https://github.com/KarinaKKarinaK/vespol/releases/download/v0.13.0/vespol-x86_64-unknown-linux-musl.tar.gz"
      sha256 "fea171ab6d84fe1202cc4d56634c3a9a182f461407cec7392610305246a438ec"
    end
  end

  def install
    bin.install "vespol"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/vespol --version")
  end
end
