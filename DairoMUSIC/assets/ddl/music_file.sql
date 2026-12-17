-- 歌曲文件(同一首歌不同音质各一条)
CREATE TABLE music_file
(
    id                INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, -- 主键
    musicId           INT8         NOT NULL, -- 所属歌曲ID
    bitRate           INTEGER, -- 比特率(kbps),文件的真实比特率;是否无损按format判断(flac、wav、ape)
    sampleRate        INTEGER, -- 采样率,文件的真实采样率
    dataStartPosition INTEGER, -- 第一帧数据开始位置
    sampleCount       INTEGER, -- 采样数
    frameLength       INTEGER, -- 帧长,包括帧头
    size              INT8         NOT NULL, -- 文件大小
    format            VARCHAR(10)  NOT NULL, -- 文件格式 mp3、wav、ape、flac、mp4等
    md5               VARCHAR(32), -- 文件MD5(不同会员可以各自上传相同的文件,不唯一)
    path              VARCHAR(512) NOT NULL, -- 存储位置
    UNIQUE (musicId, bitRate)
);
CREATE INDEX idx_music_file_md5 ON music_file (md5);
