#!/bin/bash

#快速打包:只编译Linux amd64版本,并推送只包含amd64的Docker镜像
#不编译arm64、Windows、macOS,也不发布到GitHub(完整发布用build_all.sh)
#注意:推送的 dairo-music:版本号 和 :latest 只包含amd64,arm64的机器拉取不到,下次执行build_all.sh后恢复
#Jenkins里把 build_all.sh 换成这个脚本即可,需要的环境变量和build_all.sh一样(DOCKER_USER、DOCKER_PASSWORD、HOST_PROJECT_DIR等)

#遇到错误立即停止
set -e

# 进入项目根目录
cd "$(dirname "$0")/../.."

#删除上次编译的文件,否则build目录里会一直留着以前版本的二进制文件
rm -rf ./build

export ARCHS=amd64
./document/build/build_music.sh
./document/build/build_music_docker.sh
