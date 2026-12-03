-- 歌曲的所有文件,音质从低到高
-- @name select_by_music
-- @param music_id:i64
-- @return List<MusicFile>
select * from music_file where musicId = :music_id order by bitRate;

-- ------------------------------

-- 通过MD5获取会员可以使用的歌曲ID:公开的歌曲和自己的私有歌曲(不包括已删除的歌曲),自己上传的优先
-- @name select_visible_by_md5
-- @param md5:String
-- @param user_id:i64
-- @return i64?
select f.musicId
from music_file f
         inner join music m on m.id = f.musicId
where f.md5 = :md5 and m.deleteFlag = 0 and (m.privateFlag = 0 or m.uploadUserId = :user_id)
order by m.uploadUserId is :user_id desc, m.id
limit 1;

-- ------------------------------

-- 通过MD5获取可以合并到的歌曲ID(不包括已删除的歌曲):
-- 只合并到公开范围相同的歌曲,并且是同一个人上传的,或者不属于任何会员的公开歌曲
-- 不合并到别的会员上传的歌曲,否则那个会员以后改成仅自己可见、删除时,这首歌也跟着消失
-- @name select_merge_target
-- @param md5:String
-- @param music_id:i64 当前歌曲ID
-- @param private_flag:i64 当前歌曲是否仅自己可见
-- @param user_id:i64? 当前歌曲的上传人
-- @return i64?
select f.musicId
from music_file f
         inner join music m on m.id = f.musicId
where f.md5 = :md5 and m.id != :music_id and m.deleteFlag = 0 and m.privateFlag = :private_flag
  and (m.uploadUserId = :user_id or (m.uploadUserId is null and m.privateFlag = 0))
order by m.id
limit 1;

-- ------------------------------

-- 歌单里所有歌曲的文件
-- @name select_by_favorite
-- @param favorite_id:i64
-- @return List<MusicFile>
select * from music_file where musicId in (select musicId from user_music where favoriteId = :favorite_id);

-- ------------------------------

-- 会员所有歌单里的歌曲的文件
-- @name select_by_user
-- @param user_id:i64
-- @return List<MusicFile>
select * from music_file where musicId in (select musicId from user_music where userId = :user_id);

-- ------------------------------

-- 多首歌曲的文件
-- @name select_by_musics
-- @param music_ids:List<i64>
-- @return List<MusicFile>
select * from music_file where 1 = 1
-- @each music_ids seq="," open="and musicId in (" close=")" item="id"
:id
-- @end


-- ------------------------------

-- 删除歌曲的歌曲文件(彻底删除歌曲时)
-- @name delete_by_music
-- @param music_id:i64
delete from music_file where musicId = :music_id;
