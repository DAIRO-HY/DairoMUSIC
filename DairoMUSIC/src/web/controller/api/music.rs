//! 客户端:歌曲

use crate::dao::music_collect_dao::MusicCollect;
use crate::dao::music_dao::Music;
use crate::dao::music_lrc_dao::MusicLrc;
use crate::dao::music_complaint_dao::MusicComplaint;
use crate::dao::music_correct_dao::MusicCorrect;
use crate::dao::{music_video_dao, music_collect_dao, music_complaint_dao, music_correct_dao, music_dao, music_file_dao, music_lrc_dao, user_dao, user_music_dao};
use crate::service::music_service::{self, MusicVo};
use crate::service::{collect_service, dfs_service, video_task, vip_service};
use crate::util::time_util;
use crate::web::biz_error::BizError;
use crate::web::filter::user_auth::LoginUser;
use crate::web::form;
use crate::web::model::non_empty;
use crate::{biz_error, db};
use hyperoute_core::Ext;
use hyperoute_macro::{GET, POST};
use serde::Serialize;
use std::collections::HashSet;
use validator::Validate;

/// 歌曲来源:采集平台
const SOURCE_COLLECT: i64 = 2;

/// 曲库搜索结果的最大数量
const SEARCH_LIMIT: usize = 30;

/// 搜索结果里,前几条只放曲库的结果,之后曲库和采集平台的结果交替排列
const SEARCH_LOCAL_FIRST: usize = 5;

/// 一次最多提交的播放记录数量
const PLAY_LIMIT: usize = 500;


/// 搜索歌曲:曲库和采集平台同时搜索,结果混合在一起返回
/// 前5条是曲库的结果,之后采集平台、曲库的结果交替排列(第6条是采集平台的,第7条是曲库的,以此类推),一边没有了时剩下的接在后面
/// 采集平台搜索失败、没有启用采集时只返回曲库的结果
#[GET("/api/music/search")]
pub async fn search(login: Ext<LoginUser>, key: String) -> Result<Vec<MusicVo>, BizError> {
    let key = key.trim().to_string();
    if key.is_empty() {
        return Ok(Vec::new());
    }
    if key.chars().count() > 64 {
        return Err(biz_error!("搜索关键词太长"));
    }
    let (local, collect) = tokio::join!(search_local(&login, &key), search_collect_list(&login, &key));
    let local = local?;
    let collect = match collect {
        Ok(list) => remove_in_library(list, &local).await?,
        Err(e) => {
            eprintln!("-->采集平台搜索失败: {}", e);
            Vec::new()
        }
    };
    Ok(mix_search_result(local, collect))
}

/// 混合曲库和采集平台的搜索结果:前SEARCH_LOCAL_FIRST条是曲库的,之后采集平台、曲库交替,一边没有了时剩下的接在后面
fn mix_search_result<T>(local: Vec<T>, collect: Vec<T>) -> Vec<T> {
    let mut result = Vec::with_capacity(local.len() + collect.len());
    let mut local = local.into_iter();
    let mut collect = collect.into_iter();
    result.extend(local.by_ref().take(SEARCH_LOCAL_FIRST));
    loop {
        let (a, b) = (collect.next(), local.next());
        if a.is_none() && b.is_none() {
            break;
        }
        result.extend(a);
        result.extend(b);
    }
    result
}

/// 去掉采集平台搜索结果里已经在曲库搜索结果里的歌曲(加入过曲库的),同一首歌不重复显示
async fn remove_in_library(list: Vec<MusicVo>, local: &[MusicVo]) -> Result<Vec<MusicVo>, BizError> {
    let local_ids: HashSet<i64> = local.iter().map(|it| it.id).collect();
    let mut extras = HashSet::new();
    let mut ctx = lib_db::get_context();
    let mut result = Vec::with_capacity(list.len());
    for it in list {
        let Some(extra) = it.collect.as_ref().map(|c| c.extra.clone()) else {
            continue;
        };

        //采集平台偶尔会返回重复的视频
        if !extras.insert(extra.clone()) {
            continue;
        }
        if let Some(collect) = music_collect_dao::select_by_extra(&mut ctx, extra).await? {
            if local_ids.contains(&collect.musicId) {
                continue;
            }
        }
        result.push(it);
    }
    Ok(result)
}

/// 从曲库搜索歌曲
/// 关键词和按空格、横线拆开的词,歌名或歌手包含任意一个就算匹配,按匹配程度排序
async fn search_local(login: &LoginUser, key: &str) -> Result<Vec<MusicVo>, BizError> {
    let key = key.to_string();
    let mut keys = vec![key.clone()];
    for it in key.split([' ', '-']).map(str::trim).filter(|it| !it.is_empty()) {
        if !keys.iter().any(|k| k == it) {
            keys.push(it.to_string());
        }
    }
    let mut ctx = lib_db::get_context();
    let list = music_dao::search(&mut ctx, keys.clone(), login.is_test as i64, login.id).await?;
    let upper_keys: Vec<String> = keys.iter().map(|it| it.to_uppercase()).collect();
    let mut list: Vec<(i64, Music)> = list.into_iter().map(|it| (search_weight(&key, &upper_keys, &it), it)).collect();
    list.sort_by(|a, b| b.0.cmp(&a.0));
    list.truncate(SEARCH_LIMIT);

    //带上播放用的文件
    let ids: Vec<i64> = list.iter().map(|(_, it)| it.id).collect();
    let files = if ids.is_empty() {
        Vec::new()
    } else {
        music_file_dao::select_by_musics(&mut ctx, ids).await?
    };
    let file_map = music_service::group_files(&files);
    let vip_limited = vip_service::is_limited(login);
    let result = list
        .into_iter()
        .map(|(_, it)| {
            MusicVo {
                id: it.id,
                name: it.name,
                artist: it.artist,
                album: it.album,
                logo: dfs_service::file_url(it.logo.as_deref()),
                duration: it.duration,
                video_state: it.videoState,
                play_count: Some(it.playCount),
                audit_state: None,
                is_mine: it.uploadUserId == Some(login.id),
                is_public: it.privateFlag == 0,
                files: music_service::files_of(&file_map, it.id, vip_limited),
                ..Default::default()
            }
        })
        .collect();
    Ok(result)
}

/// 搜索结果的排序权重,和老版本的规则一致
fn search_weight(key: &str, upper_keys: &[String], music: &Music) -> i64 {
    let name = music.name.clone().unwrap_or_default();
    let upper_name = name.to_uppercase();
    let upper_key = key.to_uppercase();
    let mut weight = 0;
    if name == key {
        weight += 100_000_000;
    }
    if upper_name == upper_key {
        weight += 10_000_000;
    }
    if name.contains(key) {
        weight += 1_000_000;
    }
    if upper_name.contains(&upper_key) {
        weight += 100_000;
    }
    if upper_keys.contains(&upper_name) {
        weight += 1_000;
    }
    if upper_keys.iter().any(|it| upper_name.contains(it.as_str())) {
        weight += 100;
    }
    for value in [&music.artist, &music.album, &music.tag] {
        let Some(value) = value.as_ref().filter(|it| !it.is_empty()) else {
            continue;
        };
        let upper = value.to_uppercase();
        if upper_keys.contains(&upper) {
            weight += 10;
        }
        if upper_keys.iter().any(|it| upper.contains(it.as_str())) {
            weight += 1;
        }
    }
    weight
}

/// 从采集平台搜索(已经合并到/api/music/search)
/// 保留给老版本的客户端:返回空数组,老版本同时调用这两个接口,采集平台的结果不会重复显示
#[GET("/api/music/search_collect")]
#[allow(unused_variables)]
pub async fn search_collect(login: Ext<LoginUser>, key: Option<String>) -> Result<Vec<MusicVo>, BizError> {
    Ok(Vec::new())
}

/// 从采集平台搜索,结果的id为0
async fn search_collect_list(login: &LoginUser, key: &str) -> Result<Vec<MusicVo>, String> {
    let key = key.replace(' ', "");
    if login.is_test || key.is_empty() {
        //测试账号不能从采集平台搜索
        return Ok(Vec::new());
    }
    let list = collect_service::search(&key).await?;
    let result = list
        .into_iter()
        .map(|it| MusicVo {
            name: Some(it.name),
            logo: it.logo,
            collect: music_service::collect_vo(Some(it.platform), Some(it.extra)),
            is_public: true,
            ..Default::default()
        })
        .collect();
    Ok(result)
}

/// 提交播放记录:一首歌自然播放完成算一次,播放次数加1
/// 离线播放的记录由客户端保存,有网络之后一起提交,所以同一首歌可以出现多次
#[POST("/api/music/play")]
pub async fn play(login: Ext<LoginUser>, form: form::MusicPlay) -> Result<(), BizError> {
    //按出现的顺序统计每首歌的播放次数
    let mut counts: Vec<(i64, i64)> = Vec::new();
    let mut total = 0;
    for it in form.ids.split(',').map(str::trim).filter(|it| !it.is_empty()) {
        let Ok(id) = it.parse::<i64>() else {
            return Err(biz_error!("歌曲ID格式错误"));
        };
        total += 1;
        if total > PLAY_LIMIT {
            return Err(biz_error!("一次最多提交500条播放记录"));
        }

        //采集平台的搜索结果(还没有添加到曲库)ID为0,不计
        if id <= 0 {
            continue;
        }
        match counts.iter_mut().find(|(music_id, _)| *music_id == id) {
            Some((_, count)) => *count += 1,
            None => counts.push((id, 1)),
        }
    }

    //不存在、已删除、别人的私有歌曲不报错,否则客户端保存的记录会一直提交失败
    //会员播放歌曲的次数和歌曲的播放次数一起增加,不计的歌曲也不计入会员的次数
    let mut ctx = db::begin().await?;
    let mut user_count = 0;
    for (id, count) in counts {
        if music_dao::add_play_count(&mut ctx, id, count, login.id).await? > 0 {
            user_count += count;
        }
    }
    if user_count > 0 {
        user_dao::add_play_count(&mut ctx, login.id, user_count).await?;
    }
    ctx.commit().await?;
    Ok(())
}

/// 歌曲详情
#[GET("/api/music/detail")]
pub async fn detail(login: Ext<LoginUser>, id: i64) -> Result<MusicVo, BizError> {
    let mut ctx = lib_db::get_context();
    let mut unavailable = false;
    let music = match music_dao::select_detail(&mut ctx, id, login.id).await? {
        Some(it) => it,
        None => {
            //收藏之后作者改成不公开的歌曲,只返回基本信息
            if user_music_dao::count_by_user_music(&mut ctx, login.id, id).await? == 0 {
                return Err(BizError::not_found());
            }
            unavailable = true;
            match music_dao::select_detail(&mut ctx, id, -1).await? {
                Some(it) => it,
                None => return Err(BizError::not_found()),
            }
        }
    };
    let files = music_file_dao::select_by_music(&mut ctx, id).await?;
    let files: Vec<_> = files.iter().collect();
    let mut vo = MusicVo {
        id: music.id,
        name: music.name,
        artist: music.artist,
        album: music.album,
        logo: dfs_service::file_url(music.logo.as_deref()),
        duration: music.duration,
        video_state: music.videoState,
        favorite_id: None,
        play_count: None,

        //审核状态只给信任会员看
        audit_state: login.is_friend.then_some(music.auditState),
        is_mine: music.uploadUserId == Some(login.id),
        is_public: music.privateFlag == 0,
        is_unavailable: false,
        files: music_service::file_vos(&files, vip_service::is_limited(&login)),
        collect: music_service::collect_vo(music.platform, music.extra),
    };
    if unavailable {
        music_service::set_unavailable(&mut vo);
    }
    Ok(vo)
}

/// 歌词
#[GET("/api/music/lrc")]
pub async fn lrc(login: Ext<LoginUser>, id: i64) -> Result<Vec<MusicLrc>, BizError> {
    let mut ctx = lib_db::get_context();

    //别人的私有歌曲和不存在的歌曲一样,返回空数组
    if music_dao::select_one(&mut ctx, id).await.is_ok_and(|it| !music_service::is_visible(&it, login.id)) {
        return Ok(Vec::new());
    }
    Ok(music_lrc_dao::select_by_music(&mut ctx, id).await?)
}

/// 添加采集:采集平台的搜索结果加入曲库,返回歌曲ID(已经添加过时直接返回)
#[POST("/api/music/collect")]
pub async fn collect(login: Ext<LoginUser>, form: form::MusicCollect) -> Result<i64, BizError> {
    if login.is_test {
        return Err(BizError::forbidden());
    }
    if let Err(e) = form.validate() {
        return Err(BizError::fields(e));
    }
    if form.platform != collect_service::PLATFORM_YOUTUBE || !collect_service::is_enabled() {
        return Err(BizError::field("platform", "采集平台不正确"));
    }

    //YouTube的视频ID只有字母、数字、下划线和横线
    if !form.extra.chars().all(|it| it.is_ascii_alphanumeric() || it == '_' || it == '-') {
        return Err(BizError::field("extra", "采集参数不正确"));
    }
    let mut ctx = db::begin().await?;
    if let Some(it) = music_collect_dao::select_by_extra(&mut ctx, form.extra.clone()).await? {
        return Ok(it.musicId);
    }
    let now = time_util::current_millis();
    let music = Music {
        name: Some(form.name),
        logo: non_empty(Some(form.logo)),
        sourceType: SOURCE_COLLECT,
        date: now,
        ..Default::default()
    };
    let music_id = music_dao::insert(&mut ctx, &music).await?;
    let collect = MusicCollect {
        musicId: music_id,
        extra: Some(form.extra),
        platform: Some(form.platform),
        date: now,
        state: -1,
        updateTime: now,
        ..Default::default()
    };
    music_collect_dao::insert(&mut ctx, &collect).await?;
    ctx.commit().await?;
    crate::service::collect_task::wake();

    //同时采集视频(采集服务可能还缓存着用户刚刚预览过的视频)
    video_task::request(music_id).await?;
    Ok(music_id)
}

/// 歌曲视频
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoVo {
    // 视频状态 0:未采集 1:采集中 2:有视频 3:没有视频(只有一张图片) 4:后台删除了视频 5:采集失败
    pub state: i64,

    // 原画
    pub original: Option<VideoFileVo>,

    // 流畅(原画不高于480p 25fps时和原画是同一个文件)
    pub smooth: Option<VideoFileVo>,
}

/// 视频文件
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct VideoFileVo {
    // 文件ID(客户端可以用来做缓存的key)
    pub id: i64,

    // 清晰度 1:原画 2:流畅
    pub quality: i64,

    // 状态 0:转码中 1:可以播放 2:转码失败
    pub state: i64,
    pub width: i64,
    pub height: i64,
    pub codec: Option<String>,

    // 比特率(kbps)
    pub bit_rate: Option<i64>,
    pub frame_rate: Option<i64>,

    // 时长(毫秒)
    pub duration: Option<i64>,
    pub size: Option<i64>,
    pub md5: Option<String>,

    // 播放地址,可以播放时才有;只有VIP才能看的文件(vip_only为true)没有地址
    pub url: Option<String>,

    // 是否只有VIP才能看(开启了VIP功能,并且当前会员不是VIP时,有单独的流畅版的原画是true)
    pub vip_only: bool,
}

/// 获取歌曲视频;还没有采集过视频(老的歌曲)或者采集失败超过一段时间时,开始采集
/// 采集、转码过程中客户端每隔几秒请求一次,直到可以播放
#[GET("/api/music/video")]
pub async fn video(login: Ext<LoginUser>, id: i64) -> Result<VideoVo, BizError> {
    let mut ctx = lib_db::get_context();
    let music = music_service::get_visible(&mut ctx, id, login.id).await?;
    let mut state = music.videoState;
    if (state == video_task::VIDEO_NONE || state == video_task::VIDEO_FAIL) && video_task::request(id).await? {
        state = video_task::VIDEO_COLLECTING;
    }
    let mut result = VideoVo { state, original: None, smooth: None };
    if state != video_task::VIDEO_OK {
        return Ok(result);
    }
    for it in music_video_dao::select_by_music(&mut ctx, id).await? {
        let vo = VideoFileVo {
            id: it.id,
            quality: it.quality,
            state: it.state,
            width: it.width,
            height: it.height,
            codec: it.codec,
            bit_rate: it.bitRate,
            frame_rate: it.frameRate,
            duration: it.duration,
            size: it.size,
            md5: it.md5,
            url: if it.state == 1 { dfs_service::file_url(it.path.as_deref()) } else { None },
            vip_only: false,
        };
        if it.quality == video_task::QUALITY_ORIGINAL {
            result.original = Some(vo);
        } else {
            result.smooth = Some(vo);
        }
    }

    //原画不高于480p 25fps时没有单独的流畅版,使用原画
    if result.smooth.is_none() {
        result.smooth = result.original.clone();
    } else if vip_service::is_limited(&login) {
        //不是VIP的会员只能看流畅版(流畅版转码失败时还是可以看原画,否则这个视频就看不了了)
        let smooth_failed = result.smooth.as_ref().is_some_and(|it| it.state == 2);
        if let Some(original) = result.original.as_mut().filter(|_| !smooth_failed) {
            original.url = None;
            original.vip_only = true;
        }
    }
    Ok(result)
}

/// 信任会员审核歌曲(审核状态在歌曲详情里返回)
/// - audit_state 0:待审核 1:通过 2:拒绝(APP搜索不显示)
#[POST("/api/music/audit")]
pub async fn audit(login: Ext<LoginUser>, id: i64, audit_state: i64) -> Result<(), BizError> {
    if !login.is_friend {
        return Err(BizError::forbidden());
    }
    if !(0..=2).contains(&audit_state) {
        return Err(biz_error!("审核状态不正确"));
    }
    let mut ctx = lib_db::get_context();
    let music = music_service::get_visible(&mut ctx, id, login.id).await?;
    if music.auditState != audit_state {
        music_dao::set_audit_state(&mut ctx, vec![id], audit_state).await?;

        //拒绝之后所有人都搜索不到这首歌,记录是谁修改的
        println!("-->信任会员(ID:{})把歌曲(ID:{})的审核状态从{}改成了{}", login.id, id, music.auditState, audit_state);
    }
    Ok(())
}

/// 纠正歌名、歌手、专辑;信任会员提交的直接生效,其他会员的等后台处理
#[POST("/api/music/correct")]
pub async fn correct(login: Ext<LoginUser>, form: form::MusicCorrect) -> Result<(), BizError> {
    if let Err(e) = form.validate() {
        return Err(BizError::fields(e));
    }
    let mut ctx = db::begin().await?;
    let music = match music_dao::select_one(&mut ctx, form.id).await {
        Ok(it) if music_service::is_visible(&it, login.id) => it,
        _ => return Err(BizError::not_found()),
    };
    let mut changes = Vec::new();
    let mut name = music.name.clone();
    let mut artist = music.artist.clone();
    let mut album = music.album.clone();
    for (field, value, current) in [("name", form.name, &mut name), ("artist", form.artist, &mut artist), ("album", form.album, &mut album)] {
        let value = value.trim().to_string();
        if value.is_empty() || Some(&value) == current.as_ref() {
            continue;
        }
        changes.push(CorrectData {
            field,
            before: current.clone(),
            after: value.clone(),
        });
        *current = Some(value);
    }
    if changes.is_empty() {
        return Ok(());
    }
    let now = time_util::current_millis();
    let correct = MusicCorrect {
        musicId: form.id,
        data: serde_json::to_string(&changes).unwrap(),
        state: if login.is_friend { 1 } else { 0 },
        userId: login.id,
        date: now,
        handleTime: login.is_friend.then_some(now),
        ..Default::default()
    };
    music_correct_dao::insert(&mut ctx, &correct).await?;
    if login.is_friend {
        music_dao::correct(&mut ctx, form.id, name, artist, album).await?;
    }
    ctx.commit().await?;
    Ok(())
}

/// 纠错内容
#[derive(Serialize)]
struct CorrectData {
    field: &'static str,
    before: Option<String>,
    after: String,
}

/// 投诉歌曲
#[POST("/api/music/complaint")]
pub async fn complaint(login: Ext<LoginUser>, form: form::Content) -> Result<(), BizError> {
    if let Err(e) = form.validate() {
        return Err(BizError::fields(e));
    }
    let complaint = MusicComplaint {
        userId: login.id,
        musicId: form.id,
        content: form.content,
        date: time_util::current_millis(),
        ..Default::default()
    };
    let mut ctx = lib_db::get_context();
    if music_dao::select_one(&mut ctx, form.id).await.is_ok_and(|it| !music_service::is_visible(&it, login.id)) {
        return Err(BizError::not_found());
    }
    music_complaint_dao::insert(&mut ctx, &complaint).await?;
    Ok(())
}

/// 投诉理由的选项
#[GET("/api/music/complaint_samples")]
pub async fn complaint_samples() -> Vec<&'static str> {
    vec!["音质不符", "与歌名不符", "歌曲不完整", "被植入广告", "没有声音", "歌曲不合法"]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mix(local: usize, collect: usize) -> String {
        let local: Vec<String> = (1..=local).map(|it| format!("L{}", it)).collect();
        let collect: Vec<String> = (1..=collect).map(|it| format!("C{}", it)).collect();
        mix_search_result(local, collect).join(",")
    }

    #[test]
    fn mix_search_result_test() {
        //前5条是曲库的,之后采集平台、曲库交替
        assert_eq!(mix(8, 5), "L1,L2,L3,L4,L5,C1,L6,C2,L7,C3,L8,C4,C5");
        //曲库不到5条时,采集平台的结果接在后面
        assert_eq!(mix(3, 2), "L1,L2,L3,C1,C2");
        assert_eq!(mix(0, 2), "C1,C2");
        //采集平台没有结果、比曲库少时
        assert_eq!(mix(7, 0), "L1,L2,L3,L4,L5,L6,L7");
        assert_eq!(mix(9, 1), "L1,L2,L3,L4,L5,C1,L6,L7,L8,L9");
    }
}
