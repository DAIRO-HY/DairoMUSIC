-- 歌曲
CREATE TABLE music
(
    id         INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, -- 主键
    name       VARCHAR(300), -- 歌名
    artist     VARCHAR(128), -- 歌手
    album      VARCHAR(128), -- 专辑
    logo       VARCHAR(512), -- 封面图片
    duration   INTEGER, -- 时长(毫秒)
    tag        VARCHAR(64), -- 标签
    year       INTEGER, -- 年代
    playCount  INTEGER NOT NULL default 0, -- 播放次数
    sourceType INTEGER NOT NULL, -- 歌曲来源 0:后台上传 1:会员上传 2:采集平台
    date       INT8    NOT NULL, -- 采集/添加时间(毫秒)
    collectState INTEGER NOT NULL default 0, -- 采集状态 0:采集中 1:采集失败 100:采集完成
    auditState INTEGER NOT NULL default 0, -- 审核状态 0:待审核 1:通过 2:拒绝(APP搜索不显示)
    maxBitRate INTEGER NOT NULL default 0, -- 最大比特率
    testFlag   INTEGER NOT NULL default 0, -- 应用市场审核专用的测试歌曲
    deleteFlag INTEGER NOT NULL default 0, -- 是否删除
    deleteTime INT8, -- 删除时间(毫秒)
    videoState INTEGER NOT NULL default 0, -- 视频状态 0:未采集 1:采集中 2:有视频 3:没有视频(只有一张图片) 4:后台删除了视频 5:采集失败
    videoTime  INT8, -- 视频状态的修改时间(毫秒),采集失败后按这个时间判断是否重试
    uploadUserId INT8, -- 上传的会员ID,不是会员上传的、以及没有记录上传人的老数据为空
    privateFlag INTEGER NOT NULL default 0, -- 是否仅上传人自己可见(0:公开)
    customName INTEGER NOT NULL default 0 -- 上传时是否指定了歌名(指定了就不再使用文件里的歌名)
);
CREATE INDEX idx_music_name ON music (name);
CREATE INDEX idx_music_artist ON music (artist);
CREATE INDEX idx_music_tag ON music (tag);
CREATE INDEX idx_music_collected ON music (collectState);
CREATE INDEX idx_music_audit_state ON music (auditState);
-- 只包含已删除的歌曲(自动彻底删除时使用);不能对deleteFlag建普通索引,没删除的歌曲占绝大多数,
-- SQLite会用它查找没删除的歌曲,结果要扫描整个曲库(歌单的歌曲数等查询非常慢)
CREATE INDEX idx_music_deleted ON music (deleteTime) WHERE deleteFlag = 1;
CREATE INDEX idx_music_video_state ON music (videoState);
CREATE INDEX idx_music_private ON music (logo) WHERE privateFlag = 1;
