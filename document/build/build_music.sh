#!/bin/bash

#编译Linux版本(amd64、arm64),在rust容器里编译,arm64通过QEMU模拟编译
#环境变量ARCHS:要编译的架构,默认"amd64 arm64"(build_linux_amd64.sh只编译amd64)

#遇到错误立即停止
set -e

archs=${ARCHS:-amd64 arm64}

#前提条件 安装 QEMU binfmt,目的:在amd64位linux系统上编译arm64位linux二进制文件
if [[ " $archs " == *" arm64 "* ]]; then
  docker run --privileged --rm tonistiigi/binfmt --install all
fi

# 当前 sh 文件所在目录
script_dir="$(cd "$(dirname "$0")" && pwd)"

# 项目目录
project_root="$(cd "$script_dir/../.." && pwd)"

#先创建文件夹
mkdir -p $project_root/build

# 获取版本号
version=$(sed -n 's/^version = "\(.*\)"/\1/p' $project_root/DairoMUSIC/Cargo.toml)

#挂载到编译容器的目录一定是宿主机上的绝对路径
#在Jenkins容器里调用docker时,当前目录是Jenkins容器里的路径,需要通过环境变量指定宿主机上的路径
#也可以指定Docker命名卷的卷名(document/docker-build/build-linux.sh使用这种方式)
host_project_dir=${HOST_PROJECT_DIR:-$project_root}
host_cargo_dir=${HOST_CARGO_DIR:-$HOME/.cargo}
host_cargo_registry=${HOST_CARGO_REGISTRY:-$host_cargo_dir/registry}

docker_rust_build(){
  #不同架构使用不同的编译目录,避免每次都要重新编译
  docker run --platform "linux/$1" --rm \
    -v $host_project_dir:/home/rust/src \
    -v $host_cargo_registry:/usr/local/cargo/registry \
    -e CARGO_TARGET_DIR=/home/rust/src/target/linux-$1 \
    -w /home/rust/src rust:1.99.1 \
    sh -c "cargo build --release --package DairoMUSIC"
}

#打包各架构的linux二进制文件
for arch in $archs; do
  docker_rust_build $arch
  cp $project_root/target/linux-$arch/release/DairoMUSIC $project_root/build/DairoMUSIC-linux-$arch-$version
done
