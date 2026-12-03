//! 客户端:上传本地歌曲

use crate::application;
use crate::dao::music_collect_dao::MusicCollect;
use crate::dao::music_dao::Music;
use crate::dao::{music_collect_dao, music_dao, music_file_dao, user_dao, user_favorite_dao, user_music_dao};
use crate::service::{collect_service, music_service};
use crate::util::time_util;
use crate::web::biz_error::BizError;
use crate::web::filter::user_auth::LoginUser;
use crate::web::model::non_empty;
use crate::{biz_error, db};
use hyperoute_core::{BodyStream, Ext};
use hyperoute_macro::{GET, POST};
use rand::distr::{Alphanumeric, SampleString};
use sqlx_context::DbContext;
use std::path::PathBuf;
use tokio::io::AsyncWriteExt;

/// 歌曲来源:会员上传
pub const SOURCE_USER_UPLOAD: i64 = 1;

/// 上传文件的最大大小
const MAX_SIZE: u64 = 500 * 1024 * 1024;

/// 支持上传的格式
const ALLOW_EXTS: [&str; 8] = ["mp3", "flac", "wav", "ape", "m4a", "aac", "ogg", "wma"];

/// 上传的歌曲文件保存目录(等后台转码后上传到DairoDFS)
pub fn upload_dir() -> PathBuf {
    PathBuf::from(&application::ARGS.data_dir).join("upload")
}

/// 已经有这个文件时直接返回歌曲ID,不用再上传;没有时返回404
/// 只匹配公开的歌曲和自己的私有歌曲
/// - md5 文件的MD5
#[GET("/api/music/upload/by_md5")]
pub async fn by_md5(login: Ext<LoginUser>, md5: String) -> Result<i64, BizError> {
    let mut ctx = lib_db::get_context();
    match music_file_dao::select_visible_by_md5(&mut ctx, md5.to_lowercase(), login.id).await? {
        Some(it) => Ok(it),
        None => Err(BizError::not_found()),
    }
}

/// 上传歌曲文件,请求体直接放文件内容,返回歌曲ID
/// 上传后由后台转码、上传到DairoDFS,完成之前歌曲的状态为"采集中"
/// - name 文件名(带扩展名),没有指定歌名时去掉扩展名后作为歌名
/// - is_public 是否公开,false:仅自己可见。不传时公开(老的客户端没有这个参数,保持原来的行为)
/// - title,artist,album 歌名、歌手、专辑,指定了就不再使用文件里的
#[POST("/api/music/upload")]
pub async fn upload(
    login: Ext<LoginUser>,
    name: String,
    is_public: Option<bool>,
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    body: BodyStream,
) -> Result<i64, BizError> {
    if login.is_test {
        return Err(BizError::forbidden());
    }
    let info = UploadInfo {
        source_type: SOURCE_USER_UPLOAD,
        user_id: Some(login.id),
        is_private: !is_public.unwrap_or(true),
        title: non_empty(title),
        artist: non_empty(artist),
        album: non_empty(album),
    };
    save_upload(name, body, info).await
}

/// 获取自己上传的歌曲
/// 不存在、已删除、别人的私有歌曲返回404;公开的歌曲但不是自己上传的返回403
async fn get_mine(ctx: &mut DbContext, id: i64, user_id: i64) -> Result<Music, BizError> {
    let music = music_service::get_visible(ctx, id, user_id).await?;
    if music.uploadUserId != Some(user_id) {
        return Err(BizError::forbidden());
    }
    Ok(music)
}

/// 修改自己上传的歌曲是否公开,审核状态不变
#[POST("/api/music/upload/visibility")]
pub async fn visibility(login: Ext<LoginUser>, id: i64, is_public: bool) -> Result<(), BizError> {
    let mut ctx = db::begin().await?;
    get_mine(&mut ctx, id, login.id).await?;
    music_dao::set_private(&mut ctx, id, login.id, !is_public as i64).await?;
    ctx.commit().await?;
    Ok(())
}

/// 删除自己上传的歌曲,同时从自己的歌单里移除
/// 和后台删除一样只是标记为删除,30天之后自动彻底删除
#[POST("/api/music/upload/delete")]
pub async fn delete(login: Ext<LoginUser>, id: i64) -> Result<(), BizError> {
    let mut ctx = db::begin().await?;
    get_mine(&mut ctx, id, login.id).await?;
    music_dao::set_deleted(&mut ctx, id, time_util::current_millis()).await?;
    for it in user_music_dao::select_by_music(&mut ctx, id).await? {
        if it.userId == login.id {
            user_music_dao::delete_by_favorite_music(&mut ctx, it.favoriteId, id).await?;
            user_favorite_dao::refresh_music_count(&mut ctx, it.favoriteId).await?;
        }
    }
    ctx.commit().await?;
    Ok(())
}

/// 上传的歌曲的信息,默认值是后台上传(公开,没有上传人)
#[derive(Default)]
pub struct UploadInfo {
    // 歌曲来源 0:后台上传 1:会员上传
    pub source_type: i64,

    // 上传的会员ID
    pub user_id: Option<i64>,

    // 是否仅自己可见
    pub is_private: bool,

    // 歌名、歌手、专辑,没有指定时为None
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
}

/// 保存上传的歌曲文件,添加歌曲和处理任务,返回歌曲ID(APP和后台上传歌曲共用)
/// - name 文件名(带扩展名),没有指定歌名时去掉扩展名后作为歌名
pub async fn save_upload(name: String, mut body: BodyStream, info: UploadInfo) -> Result<i64, BizError> {
    let name = name.trim().to_string();
    let Some((title, ext)) = name.rsplit_once('.') else {
        return Err(BizError::field("name", "文件名需要带扩展名"));
    };
    let ext = ext.to_lowercase();
    if !ALLOW_EXTS.contains(&ext.as_str()) {
        return Err(BizError::field("name", "不支持这种格式的文件"));
    }
    if title.is_empty() || title.chars().count() > 300 {
        return Err(BizError::field("name", "文件名长度不正确"));
    }

    for (field, value, max) in [("title", &info.title, 300), ("artist", &info.artist, 128), ("album", &info.album, 128)] {
        if value.as_ref().is_some_and(|it| it.chars().count() > max) {
            return Err(BizError::field(field, &format!("长度不能超过{}", max)));
        }
    }

    //先保存到上传目录,完成后再改名,中途失败时不会留下不完整的文件
    let dir = upload_dir();
    tokio::fs::create_dir_all(&dir).await?;
    let file_name = format!("{}.{}", Alphanumeric.sample_string(&mut rand::rng(), 24), ext);
    let temp_path = dir.join(format!("{}.uploading", file_name));
    let mut file = tokio::fs::File::create(&temp_path).await?;
    let mut size = 0u64;
    while let Some(chunk) = body.next_chunk().await {
        let chunk = match chunk {
            Ok(it) => it,
            Err(e) => {
                drop(file);
                let _ = tokio::fs::remove_file(&temp_path).await;
                return Err(biz_error!(format!("上传中断: {}", e)));
            }
        };
        size += chunk.len() as u64;
        if size > MAX_SIZE {
            drop(file);
            let _ = tokio::fs::remove_file(&temp_path).await;
            return Err(biz_error!("文件不能超过500MB"));
        }
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    drop(file);
    if size == 0 {
        let _ = tokio::fs::remove_file(&temp_path).await;
        return Err(biz_error!("文件内容为空"));
    }
    tokio::fs::rename(&temp_path, dir.join(&file_name)).await?;

    //添加歌曲和采集任务,由后台处理
    let now = time_util::current_millis();
    let mut ctx = db::begin().await?;

    //上传的过程中会员可能注销了账号,这时不能再添加歌曲
    if let Some(user_id) = info.user_id
        && !user_dao::select_one(&mut ctx, user_id).await.is_ok_and(|it| it.state == 1)
    {
        let _ = tokio::fs::remove_file(dir.join(&file_name)).await;
        return Err(BizError::unauthorized());
    }
    let music = Music {
        customName: info.title.is_some() as i64,
        name: info.title.or(Some(title.to_string())),
        artist: info.artist,
        album: info.album,
        sourceType: info.source_type,
        uploadUserId: info.user_id,
        privateFlag: info.is_private as i64,
        date: now,
        ..Default::default()
    };
    let music_id = music_dao::insert(&mut ctx, &music).await?;
    let collect = MusicCollect {
        musicId: music_id,
        extra: Some(file_name),
        platform: Some(collect_service::PLATFORM_USER_UPLOAD.to_string()),
        date: now,
        state: -1,
        updateTime: now,
        ..Default::default()
    };
    music_collect_dao::insert(&mut ctx, &collect).await?;
    ctx.commit().await?;
    crate::service::collect_task::wake();
    Ok(music_id)
}
