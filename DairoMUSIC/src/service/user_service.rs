//! 会员

use crate::dao::user_dao::User;
use crate::dao::user_favorite_dao::UserFavorite;
use crate::dao::user_login_dao::UserLogin;
use crate::dao::{music_dao, user_dao, user_favorite_dao, user_login_dao};
use crate::util::time_util;
use rand::distr::{Alphanumeric, SampleString};
use sqlx_context::DbContext;

/// "我喜欢"歌单的名称
pub const LIKE_FAVORITE_NAME: &str = "我喜欢的音乐";

/// 检查用户名,返回保存到数据库的用户名(小写)
/// 3到32位的字母、数字、下划线,不区分大小写;不能有@,登录时用来区分邮箱和用户名
pub fn check_name(name: &str) -> Result<String, &'static str> {
    let name = name.trim().to_lowercase();
    if !(3..=32).contains(&name.len()) || !name.chars().all(|it| it.is_ascii_lowercase() || it.is_ascii_digit() || it == '_') {
        return Err("用户名必须是3到32位的字母、数字或下划线");
    }
    Ok(name)
}

/// 通过邮箱或者用户名获取会员(有@的是邮箱)
pub async fn select_by_account(ctx: &mut DbContext, account: &str) -> Result<Option<User>, sqlx::Error> {
    let account = account.trim();
    if account.contains('@') {
        user_dao::select_by_email(ctx, account.to_string()).await
    } else {
        user_dao::select_by_name(ctx, account.to_lowercase()).await
    }
}

/// 创建"我喜欢"歌单(每个会员都有一个)
pub async fn add_like_favorite(ctx: &mut DbContext, user_id: i64, now: i64) -> Result<(), sqlx::Error> {
    let favorite = UserFavorite {
        name: LIKE_FAVORITE_NAME.to_string(),
        likeFlag: 1,
        date: now,
        userId: user_id,
        ..Default::default()
    };
    user_favorite_dao::insert(ctx, &favorite).await?;
    Ok(())
}

/// 添加会员,同时创建"我喜欢"歌单
/// - email 邮箱(临时会员为设备标识生成的邮箱)
/// - pwd 密码哈希,临时会员为None
/// - temp 是否临时会员
pub async fn register(ctx: &mut DbContext, email: String, pwd: Option<String>, temp: bool) -> Result<i64, sqlx::Error> {
    let now = time_util::current_millis();
    let user = User {
        email: Some(email),
        pwd,
        state: 1,
        date: now,
        lastLoginTime: now,
        tempFlag: temp as i64,
        ..Default::default()
    };
    let id = user_dao::insert(ctx, &user).await?;
    add_like_favorite(ctx, id, now).await?;
    Ok(id)
}

/// 会员注销时处理会员上传的歌曲(APP里注销、后台改成注销状态共用)
/// 私有歌曲删除(30天之后自动彻底删除);公开的歌曲保留,不再属于这个会员
pub async fn clean_uploads(ctx: &mut DbContext, user_id: i64, now: i64) -> Result<(), sqlx::Error> {
    music_dao::delete_private_by_user(ctx, user_id, now).await?;
    music_dao::clear_upload_user_by_user(ctx, user_id).await?;
    Ok(())
}

/// 添加登录记录,返回登录票据(同一台设备只保留一条)
pub async fn add_login(
    ctx: &mut DbContext,
    user_id: i64,
    device_id: String,
    client_flag: i64,
    client_version: i64,
    ip: String,
) -> Result<String, sqlx::Error> {
    user_login_dao::delete_by_device(ctx, user_id, device_id.clone()).await?;
    let token = Alphanumeric.sample_string(&mut rand::rng(), 32);
    let now = time_util::current_millis();
    let login = UserLogin {
        id: 0,
        token: token.clone(),
        userId: user_id,
        deviceId: device_id,
        clientFlag: client_flag,
        clientVersion: client_version,
        ip,
        date: now,
    };
    user_login_dao::insert(ctx, &login).await?;
    user_dao::update_last_login_time(ctx, user_id, now).await?;
    Ok(token)
}
