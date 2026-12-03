//! 返回给客户端的歌曲数据

use crate::dao::music_dao::Music;
use crate::dao::music_file_dao::MusicFile;
use crate::service::{collect_service, dfs_service};
use serde::Serialize;
use std::collections::HashMap;

/// 歌曲
#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct MusicVo {
    // 歌曲ID,采集平台搜索结果(还没有添加到曲库)为0
    pub id: i64,
    pub name: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,

    // 封面地址
    pub logo: Option<String>,

    // 时长(毫秒)
    pub duration: Option<i64>,

    // 所属歌单ID(歌单里的歌曲才有)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub favorite_id: Option<i64>,

    // 视频状态 0:未采集 1:采集中 2:有视频 3:没有视频(只有一张图片) 4:后台删除了视频 5:采集失败
    pub video_state: i64,

    // 播放次数(只有曲库的搜索结果才有)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub play_count: Option<i64>,

    // 审核状态 0:待审核 1:通过 2:拒绝(只有信任会员获取歌曲详情时才有)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audit_state: Option<i64>,

    // 是不是自己上传的
    pub is_mine: bool,

    // 是否公开(false:仅上传人自己可见)
    pub is_public: bool,

    // 作者现在没有公开这首歌,不能播放(只有自己的歌单里收藏的歌曲才会是true)
    pub is_unavailable: bool,

    // 所有音质的文件,按比特率从低到高排序,还没有采集完成时为空数组
    pub files: Vec<FileVo>,

    // 采集信息,文件为空时可以用采集平台的地址播放
    pub collect: Option<CollectVo>,
}

/// 歌曲文件
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FileVo {
    // 文件ID(不会改变,客户端可以用来做缓存的key)
    pub id: i64,

    // 文件的MD5,老数据可能为空
    pub md5: Option<String>,

    pub bit_rate: Option<i64>,
    pub sample_rate: Option<i64>,
    pub data_start_position: Option<i64>,
    pub sample_count: Option<i64>,
    pub frame_length: Option<i64>,
    pub size: i64,
    pub format: String,

    // 播放地址;只有VIP才能听的文件(vip_only为true)没有地址
    pub url: Option<String>,

    // 是否只有VIP才能听(开启了VIP功能,并且当前会员不是VIP时,除了最低音质的文件都是true)
    pub vip_only: bool,
}

/// 采集信息
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CollectVo {
    // 采集平台
    pub platform: String,

    // 采集参数
    pub extra: String,

    // 采集平台的播放地址
    pub url: Option<String>,

    // 采集平台的视频预览地址(还没有收藏的歌曲直接播放,mp4)
    pub video_url: Option<String>,

    // 采集平台的视频预览采集进度地址,返回OK时可以播放
    pub video_info_url: Option<String>,
}

impl From<&MusicFile> for FileVo {
    fn from(it: &MusicFile) -> Self {
        Self {
            id: it.id,
            md5: it.md5.clone(),
            bit_rate: it.bitRate,
            sample_rate: it.sampleRate,
            data_start_position: it.dataStartPosition,
            sample_count: it.sampleCount,
            frame_length: it.frameLength,
            size: it.size,
            format: it.format.clone(),
            url: dfs_service::file_url(Some(&it.path)),
            vip_only: false,
        }
    }
}

/// 会员能不能使用这首歌:公开的歌曲,或者自己上传的(不判断是否已删除)
pub fn is_visible(music: &Music, user_id: i64) -> bool {
    music.privateFlag == 0 || music.uploadUserId == Some(user_id)
}

/// 收藏之后作者改成不公开的歌曲:只返回歌名、封面等信息,不返回文件、视频、采集信息
pub fn set_unavailable(vo: &mut MusicVo) {
    vo.is_unavailable = true;
    vo.files = Vec::new();
    vo.collect = None;
    vo.audit_state = None;
    vo.video_state = crate::service::video_task::VIDEO_STATIC;
}

/// 获取会员可以使用的歌曲;不存在、已删除、别人的私有歌曲都返回404
pub async fn get_visible(ctx: &mut sqlx_context::DbContext, id: i64, user_id: i64) -> Result<Music, crate::web::biz_error::BizError> {
    match crate::dao::music_dao::select_one(ctx, id).await {
        Ok(it) if it.deleteFlag == 0 && is_visible(&it, user_id) => Ok(it),
        _ => Err(crate::web::biz_error::BizError::not_found()),
    }
}

/// 生成采集信息
pub fn collect_vo(platform: Option<String>, extra: Option<String>) -> Option<CollectVo> {
    let (platform, extra) = (platform?, extra?);
    Some(CollectVo {
        url: collect_service::play_url(&platform, &extra),
        video_url: collect_service::video_preview_url(&platform, &extra),
        video_info_url: collect_service::video_preview_info_url(&platform, &extra),
        platform,
        extra,
    })
}

/// 转换成返回给客户端的文件列表,按比特率从低到高排序
/// - vip_limited 是否受到非VIP的限制:只有最低音质(标准音质)的文件有播放地址,其他文件标记为只有VIP才能听
///   (文件信息还是返回,VIP到期之后客户端可以继续播放以前缓存的文件)
pub fn file_vos(files: &[&MusicFile], vip_limited: bool) -> Vec<FileVo> {
    let mut files = files.to_vec();
    files.sort_by_key(|it| (it.bitRate.unwrap_or(0), it.id));
    let mut list: Vec<FileVo> = files.into_iter().map(Into::into).collect();
    if vip_limited {
        for it in list.iter_mut().skip(1) {
            it.url = None;
            it.vip_only = true;
        }
    }
    list
}

/// 按歌曲ID分组
pub fn group_files(files: &[MusicFile]) -> HashMap<i64, Vec<&MusicFile>> {
    let mut map: HashMap<i64, Vec<&MusicFile>> = HashMap::new();
    for it in files {
        map.entry(it.musicId).or_default().push(it);
    }
    map
}

/// 某首歌曲的文件列表
pub fn files_of(file_map: &HashMap<i64, Vec<&MusicFile>>, music_id: i64, vip_limited: bool) -> Vec<FileVo> {
    file_map.get(&music_id).map(|files| file_vos(files, vip_limited)).unwrap_or_default()
}

/// 把几首歌曲合并到保留的歌曲:收藏了这些歌曲的歌单改为收藏保留的歌曲,这些歌曲标记为删除
/// 保留的歌曲没有封面时,使用被合并的歌曲的封面
/// - ids 要合并的歌曲ID(不包括保留的歌曲)
/// - best_id 保留的歌曲ID
pub async fn merge(ctx: &mut sqlx_context::DbContext, ids: &[i64], best_id: i64) -> Result<(), crate::web::biz_error::BizError> {
    use crate::dao::{music_dao, user_favorite_dao, user_music_dao};
    use crate::util::time_util;
    use std::collections::BTreeSet;

    let now = time_util::current_millis();
    let Ok(best) = music_dao::select_one(ctx, best_id).await else {
        return Err(crate::biz_error!("保留的歌曲不存在"));
    };
    let mut logo = best.logo.clone();
    let mut other_uploader = false;
    let mut favorite_ids = BTreeSet::new();
    for &id in ids {
        if id == best_id {
            continue;
        }
        let Ok(music) = music_dao::select_one(ctx, id).await else {
            return Err(crate::biz_error!(format!("歌曲{}不存在", id)));
        };

        //私有歌曲只能和同一个人的私有歌曲合并,否则别人会看到私有歌曲,或者上传人失去自己的歌曲
        if music.privateFlag != best.privateFlag || (best.privateFlag == 1 && music.uploadUserId != best.uploadUserId) {
            return Err(crate::biz_error!(format!("歌曲{}和{}的公开范围不同,不能合并", id, best_id)));
        }
        other_uploader |= music.uploadUserId != best.uploadUserId;
        if logo.is_none() && music.logo.is_some() {
            logo = music.logo.clone();
        }
        for it in user_music_dao::select_by_music(ctx, id).await? {
            favorite_ids.insert(it.favoriteId);
            if user_music_dao::count_by_favorite_music(ctx, it.favoriteId, best_id).await? > 0 {
                //歌单里已经有保留的歌曲,直接删除
                user_music_dao::delete_by_favorite_music(ctx, it.favoriteId, id).await?;
            } else {
                user_music_dao::update_music_id(ctx, it.favoriteId, id, best_id).await?;
            }
        }
        music_dao::set_deleted(ctx, id, now).await?;
    }
    if other_uploader && best.uploadUserId.is_some() {
        //包含了其他人的歌曲,不再属于某个会员,否则上传人以后删除、改成仅自己可见时,其他人也不能用了
        music_dao::clear_upload_user(ctx, best_id).await?;
    }
    if logo != best.logo {
        music_dao::update_logo(ctx, best_id, logo).await?;
    }

    //歌单里的歌曲可能变少了,重新统计歌曲数
    for favorite_id in favorite_ids {
        user_favorite_dao::refresh_music_count(ctx, favorite_id).await?;
    }
    Ok(())
}

/// 歌曲删除多少天之后自动彻底删除
const PURGE_DAYS: i64 = 30;

/// 彻底删除已经标记为删除的歌曲:删除数据库记录,以及DairoDFS里的歌曲文件、视频、封面(别的地方还在使用的文件不删除)
pub async fn purge(id: i64) -> Result<(), crate::web::biz_error::BizError> {
    use crate::dao::{music_collect_dao, music_complaint_dao, music_correct_dao, music_dao, music_file_dao, music_lrc_dao, user_favorite_dao, user_music_dao};
    use crate::service::{file_clean_service, video_task};
    use crate::web::controller::api::music_upload;
    use std::collections::BTreeSet;

    if video_task::processing_id() == id {
        return Err(crate::biz_error!("歌曲的视频正在处理中,请稍后再试"));
    }
    let mut ctx = lib_db::get_context();
    let Ok(music) = music_dao::select_one(&mut ctx, id).await else {
        return Err(crate::biz_error!("歌曲不存在"));
    };
    if music.deleteFlag == 0 {
        return Err(crate::biz_error!("请先删除歌曲,再彻底删除"));
    }
    let collect = music_collect_dao::select_by_music(&mut ctx, id).await?;
    if collect.as_ref().is_some_and(|it| it.state == 0) {
        return Err(crate::biz_error!("歌曲正在处理中,请稍后再试"));
    }
    let mut ctx = crate::db::begin().await?;

    //要从DairoDFS删除的文件
    let mut paths: Vec<String> = music_file_dao::select_by_music(&mut ctx, id).await?.into_iter().map(|it| it.path).collect();
    paths.extend(video_task::delete_videos(&mut ctx, id).await?);
    paths.extend(music.logo);

    //收藏了这首歌的歌单
    let favorite_ids: BTreeSet<i64> = user_music_dao::select_by_music(&mut ctx, id).await?.into_iter().map(|it| it.favoriteId).collect();
    user_music_dao::delete_by_music(&mut ctx, id).await?;
    for favorite_id in favorite_ids {
        user_favorite_dao::refresh_music_count(&mut ctx, favorite_id).await?;
    }
    music_file_dao::delete_by_music(&mut ctx, id).await?;
    music_lrc_dao::delete_by_music(&mut ctx, id).await?;
    music_collect_dao::delete_by_music(&mut ctx, id).await?;
    music_correct_dao::delete_by_music(&mut ctx, id).await?;
    music_complaint_dao::delete_by_music(&mut ctx, id).await?;
    music_dao::delete(&mut ctx, id).await?;
    ctx.commit().await?;

    //上传之后还没有处理的歌曲文件、视频
    if let Some(extra) = collect.filter(|it| it.platform.as_deref() == Some(collect_service::PLATFORM_USER_UPLOAD)).and_then(|it| it.extra) {
        let _ = tokio::fs::remove_file(music_upload::upload_dir().join(extra)).await;
    }
    video_task::remove_upload(id).await;
    file_clean_service::remove_unused(paths).await;
    Ok(())
}

/// 启动后台任务:删除超过一段时间的歌曲自动彻底删除
pub fn start_purge_task() {
    use crate::application;
    use std::time::Duration;

    tokio::spawn(async {
        //启动一分钟之后执行第一次,之后每小时执行一次
        let mut wait = Duration::from_secs(60);
        loop {
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = application::SHUTDOWN_NOTIFY.notified() => break,
            }
            purge_expired().await;
            wait = Duration::from_secs(3600);
        }
    });
}

/// 彻底删除超过保留时间的歌曲
async fn purge_expired() {
    use crate::dao::music_dao;
    use crate::util::time_util;

    let before = time_util::current_millis() - PURGE_DAYS * 24 * 3600 * 1000;
    let mut ctx = lib_db::get_context();
    let ids = match music_dao::select_purge_ids(&mut ctx, before, 200).await {
        Ok(it) => it,
        Err(e) => {
            eprintln!("-->获取要彻底删除的歌曲失败: {}", e);
            return;
        }
    };
    for id in ids {
        match purge(id).await {
            Ok(_) => println!("-->歌曲{}删除已超过{}天,已彻底删除", id, PURGE_DAYS),
            Err(e) => eprintln!("-->彻底删除歌曲{}失败: {:?}", id, e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dao::user_favorite_dao::UserFavorite;
    use crate::dao::user_music_dao::UserMusic;
    use crate::dao::{music_dao, music_file_dao, user_favorite_dao, user_music_dao};
    use sqlx_context::DbContext;

    async fn add_music(ctx: &mut DbContext, owner: Option<i64>, private_flag: i64, md5: &str) -> i64 {
        let music = Music {
            name: Some("测试歌曲".to_string()),
            collectState: 100,
            uploadUserId: owner,
            privateFlag: private_flag,
            ..Default::default()
        };
        let id = music_dao::insert(ctx, &music).await.unwrap();
        let file = MusicFile {
            musicId: id,
            bitRate: Some(128),
            format: "mp3".to_string(),
            md5: Some(md5.to_string()),
            path: format!("/music/{}.mp3", id),
            ..Default::default()
        };
        music_file_dao::insert(ctx, &file).await.unwrap();
        id
    }

    /// 私有歌曲只有上传人能用(数据库连接池是全局的,所有检查放在一个测试里)
    #[tokio::test]
    async fn private_music() {
        let path = std::env::temp_dir().join(format!("dairo-music-test-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        lib_db::init_file(&path).await.unwrap();
        let mut ctx = lib_db::get_context();
        let catalog = add_music(&mut ctx, None, 0, "m1").await;
        let a = add_music(&mut ctx, Some(1), 1, "m2").await;
        let b = add_music(&mut ctx, Some(2), 1, "m2").await;

        //搜索、详情
        let search = |list: Vec<Music>| list.into_iter().map(|it| it.id).collect::<std::collections::BTreeSet<_>>();
        let list = music_dao::search(&mut ctx, vec!["测试".to_string()], 0, 1).await.unwrap();
        assert_eq!(search(list), [catalog, a].into());
        let list = music_dao::search(&mut ctx, vec!["没有".to_string(), "歌曲".to_string()], 0, 3).await.unwrap();
        assert_eq!(search(list), [catalog].into(), "多个关键词用or连接时也不能搜索到别人的私有歌曲");
        assert!(music_dao::select_detail(&mut ctx, a, 1).await.unwrap().is_some());
        assert!(music_dao::select_detail(&mut ctx, a, 2).await.unwrap().is_none());
        assert!(music_dao::select_detail(&mut ctx, a, 0).await.unwrap().is_none(), "分享页");
        assert!(get_visible(&mut ctx, a, 2).await.is_err());

        //按MD5查询:各自得到自己的,别人查不到
        for (user, expect) in [(1, Some(a)), (2, Some(b)), (3, None)] {
            assert_eq!(music_file_dao::select_visible_by_md5(&mut ctx, "m2".to_string(), user).await.unwrap(), expect);
        }

        //歌单里的歌曲
        let favorite = UserFavorite { name: "f".to_string(), userId: 1, ..Default::default() };
        let favorite = user_favorite_dao::insert(&mut ctx, &favorite).await.unwrap();
        for (id, sort) in [(catalog, 1), (a, 2)] {
            let it = UserMusic { favoriteId: favorite, musicId: id, userId: 1, nick: None, sort };
            user_music_dao::insert(&mut ctx, &it).await.unwrap();
        }
        for (user, count) in [(1, 2), (2, 1), (-1, 2)] {
            assert_eq!(user_music_dao::select_music_by_favorite(&mut ctx, favorite, 0, user).await.unwrap().len(), count);
            assert_eq!(user_music_dao::count_music_by_favorite(&mut ctx, favorite, 0, user).await.unwrap(), count as i64);
        }

        //收藏了别人的私有歌曲:自己的歌单里保留,歌单分配给其他会员时移除
        let it = UserMusic { favoriteId: favorite, musicId: b, userId: 1, nick: None, sort: 3 };
        user_music_dao::insert(&mut ctx, &it).await.unwrap();
        assert_eq!(user_music_dao::select_music_by_user(&mut ctx, 1).await.unwrap().len(), 3);
        assert_eq!(user_music_dao::count_by_user_music(&mut ctx, 1, b).await.unwrap(), 1);
        assert_eq!(user_music_dao::count_by_user_music(&mut ctx, 3, b).await.unwrap(), 0);
        user_music_dao::delete_others_private(&mut ctx, favorite, 1).await.unwrap();
        assert_eq!(user_music_dao::count_by_user_music(&mut ctx, 1, b).await.unwrap(), 0);
        assert_eq!(user_music_dao::count_by_user_music(&mut ctx, 1, a).await.unwrap(), 1);

        //合并:不合并到别人的私有歌曲、别的会员上传的公开歌曲;公开范围不同的也不合并
        let target = async |ctx: &mut DbContext, md5: &str, private: i64, user: Option<i64>| {
            music_file_dao::select_merge_target(ctx, md5.to_string(), 0, private, user).await.unwrap()
        };
        assert_eq!(target(&mut ctx, "m2", 0, None).await, None);
        assert_eq!(target(&mut ctx, "m2", 1, Some(3)).await, None);
        assert_eq!(target(&mut ctx, "m2", 1, Some(1)).await, Some(a));
        assert_eq!(target(&mut ctx, "m1", 0, Some(1)).await, Some(catalog));
        assert_eq!(target(&mut ctx, "m1", 1, Some(1)).await, None);
        assert!(merge(&mut ctx, &[a], catalog).await.is_err());
        assert!(merge(&mut ctx, &[a], b).await.is_err());

        //播放次数
        music_dao::add_play_count(&mut ctx, a, 1, 2).await.unwrap();
        music_dao::add_play_count(&mut ctx, a, 5, 1).await.unwrap();
        assert_eq!(music_dao::select_one(&mut ctx, a).await.unwrap().playCount, 5);

        //只有上传人能修改公开状态;公开之后别人可以使用,但是不合并到会员上传的歌曲
        music_dao::set_private(&mut ctx, a, 2, 0).await.unwrap();
        assert!(get_visible(&mut ctx, a, 2).await.is_err());
        music_dao::set_private(&mut ctx, a, 1, 0).await.unwrap();
        assert!(get_visible(&mut ctx, a, 2).await.is_ok());
        assert_eq!(target(&mut ctx, "m2", 0, Some(3)).await, None);
        assert_eq!(music_file_dao::select_visible_by_md5(&mut ctx, "m2".to_string(), 2).await.unwrap(), Some(b), "自己的优先");

        //管理员合并不同会员上传的公开歌曲之后,不再属于某个会员
        merge(&mut ctx, &[catalog], a).await.unwrap();
        assert_eq!(music_dao::select_one(&mut ctx, a).await.unwrap().uploadUserId, None);
        assert_eq!(music_file_dao::select_visible_by_md5(&mut ctx, "m1".to_string(), 1).await.unwrap(), None, "不返回已删除的歌曲");

        //注销:删除自己的私有歌曲,公开的保留但不再属于自己,别人的不受影响
        let own_public = add_music(&mut ctx, Some(2), 0, "m3").await;
        let other = add_music(&mut ctx, Some(4), 1, "m4").await;
        music_dao::delete_private_by_user(&mut ctx, 2, 1).await.unwrap();
        music_dao::clear_upload_user_by_user(&mut ctx, 2).await.unwrap();
        assert_eq!(music_dao::select_one(&mut ctx, b).await.unwrap().deleteFlag, 1);
        let it = music_dao::select_one(&mut ctx, own_public).await.unwrap();
        assert_eq!((it.deleteFlag, it.uploadUserId), (0, None));
        let it = music_dao::select_one(&mut ctx, other).await.unwrap();
        assert_eq!((it.deleteFlag, it.uploadUserId), (0, Some(4)));
        assert_eq!(music_dao::select_purge_ids(&mut ctx, 2, 10).await.unwrap(), vec![b]);
        let _ = std::fs::remove_file(&path);
    }
}
