use rust_embed::RustEmbed;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{Connection, SqliteConnection, SqlitePool};
use sqlx_context::DbContext;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

#[derive(RustEmbed)]
#[folder = "../DairoMUSIC/assets/ddl/"]
struct Assets;

/// 数据库版本号
/// 注意:升级时新增的字段(ALTER TABLE ADD COLUMN)是加在表的最后,建表语句里也必须加在最后,保持顺序一致。
/// dsl里固定的"select *"语句是按字段的位置读取的,顺序不一致时升级上来的数据库会读错字段。
/// (music表的auditState是例外:升级上来的数据库在最后,建表语句里在中间,所以music表不能写固定的"select *"语句)
const VERSION: i32 = 15;

/// 数据库文件名
pub const DB_FILE_NAME: &str = "dairo-music.sqlite";

/// 建表顺序(init_data.sql是全新安装时的初始数据,放在最后)
const SQL_FILES: [&str; 24] = [
    "admin.sql",
    "admin_token.sql",
    "admin_role.sql",
    "admin_permission.sql",
    "admin_menu_bar.sql",
    "app_version.sql",
    "artist.sql",
    "email.sql",
    "feedback.sql",
    "music.sql",
    "music_collect.sql",
    "music_complaint.sql",
    "music_correct.sql",
    "music_file.sql",
    "music_lrc.sql",
    "music_video.sql",
    "swiper.sql",
    "system_config.sql",
    "useful.sql",
    "user.sql",
    "user_favorite.sql",
    "user_login.sql",
    "user_music.sql",
    "vip_code.sql",
];

/// 版本1升级到版本2:客户端编号统一为 0:WEB 1:Android 2:IOS 3:Windows 4:Mac 5:Linux
/// 老的编号是 1:Windows 2:Mac 3:Linux 4:Android 5:Ios
const UPGRADE_V2: &str = "
alter table app_version rename column client to clientFlag;
update app_version set clientFlag = case clientFlag when 1 then 3 when 2 then 4 when 3 then 5 when 4 then 1 when 5 then 2 else clientFlag end;
alter table feedback rename column client to clientFlag;
update feedback set clientFlag = case clientFlag when 1 then 3 when 2 then 4 when 3 then 5 when 4 then 1 when 5 then 2 else clientFlag end;
";

/// 版本2升级到版本3:增加歌曲视频
const UPGRADE_V3: &str = "
alter table music add column videoState INTEGER NOT NULL default 0;
alter table music add column videoTime INT8;
CREATE INDEX idx_music_video_state ON music (videoState);
";

/// 版本3升级到版本4:系统设置下增加DairoDFS配置、采集服务配置、依赖软件三个页面,超级管理员拥有这些菜单
const UPGRADE_V4: &str = "
INSERT INTO admin_menu_bar (name, ico, url, parentId, orderNum)
SELECT it.name, NULL, it.url, (SELECT id FROM admin_menu_bar WHERE name = '系统设置' AND parentId = 0), it.orderNum
FROM (SELECT 'DairoDFS配置' AS name, '/admin/dfs_config.html' AS url, 30 AS orderNum
      UNION ALL SELECT '采集服务配置', '/admin/search_config.html', 40
      UNION ALL SELECT '依赖软件', '/admin/software.html', 50) it
WHERE EXISTS (SELECT 1 FROM admin_menu_bar WHERE name = '系统设置' AND parentId = 0)
  AND NOT EXISTS (SELECT 1 FROM admin_menu_bar m WHERE m.url = it.url);
INSERT OR IGNORE INTO admin_permission (roleId, menuId)
SELECT 1, id FROM admin_menu_bar WHERE url IN ('/admin/dfs_config.html', '/admin/search_config.html', '/admin/software.html');
";

/// 版本4升级到版本5:审核状态从state字段分出来,新增auditState(0:待审核 1:通过 2:拒绝),state只记录采集状态(0:采集中 1:采集失败 100:采集完成)
/// 原来的state 2:审核中 3:审核失败 100:正常
const UPGRADE_V5: &str = "
alter table music add column auditState INTEGER NOT NULL default 0;
update music set auditState = case state when 100 then 1 when 3 then 2 else 0 end;
update music set state = 100 where state in (2, 3);
CREATE INDEX idx_music_audit_state ON music (auditState);
";

/// 版本5升级到版本6:歌曲的state只表示采集状态,改名为collectState
const UPGRADE_V6: &str = "
alter table music rename column state to collectState;
DROP INDEX idx_music_state;
CREATE INDEX idx_music_collected ON music (collectState);
";

/// 版本6升级到版本7:增加「发现页管理」菜单(轮播图、推荐分组、歌单列表),超级管理员拥有这些菜单
const UPGRADE_V7: &str = "
INSERT INTO admin_menu_bar (name, ico, url, parentId, orderNum)
SELECT '发现页管理', 'compass-fill', NULL, 0, 50
WHERE NOT EXISTS (SELECT 1 FROM admin_menu_bar WHERE name = '发现页管理' AND parentId = 0);
INSERT INTO admin_menu_bar (name, ico, url, parentId, orderNum)
SELECT it.name, NULL, it.url, (SELECT id FROM admin_menu_bar WHERE name = '发现页管理' AND parentId = 0), it.orderNum
FROM (SELECT '轮播图' AS name, '/admin/swiper_list.html' AS url, 10 AS orderNum
      UNION ALL SELECT '推荐分组', '/admin/useful_list.html', 20
      UNION ALL SELECT '歌单列表', '/admin/favorite_list.html', 30) it
WHERE NOT EXISTS (SELECT 1 FROM admin_menu_bar m WHERE m.url = it.url);
INSERT OR IGNORE INTO admin_permission (roleId, menuId)
SELECT 1, id FROM admin_menu_bar
WHERE (name = '发现页管理' AND parentId = 0) OR url IN ('/admin/swiper_list.html', '/admin/useful_list.html', '/admin/favorite_list.html');
";

/// 版本7升级到版本8:会员增加VIP到期时间、是否永久VIP;新增「VIP兑换码」菜单(vip_code表在升级时用建表文件创建)
const UPGRADE_V8: &str = "
ALTER TABLE user ADD COLUMN vipTime INT8 NOT NULL default 0;
ALTER TABLE user ADD COLUMN vipForever INTEGER NOT NULL default 0;
INSERT INTO admin_menu_bar (name, ico, url, parentId, orderNum)
SELECT 'VIP兑换码', NULL, '/admin/vip_code_list.html', (SELECT parentId FROM admin_menu_bar WHERE url = '/admin/user_list.html'), 20
WHERE EXISTS (SELECT 1 FROM admin_menu_bar WHERE url = '/admin/user_list.html')
  AND NOT EXISTS (SELECT 1 FROM admin_menu_bar WHERE url = '/admin/vip_code_list.html');
INSERT OR IGNORE INTO admin_permission (roleId, menuId)
SELECT 1, id FROM admin_menu_bar WHERE url = '/admin/vip_code_list.html';
";

/// 版本8升级到版本9:纠错、投诉增加处理时间,投诉增加处理的管理员;新增「歌曲纠错」「歌曲投诉」菜单
const UPGRADE_V9: &str = "
ALTER TABLE music_correct ADD COLUMN handleTime INT8;
ALTER TABLE music_complaint ADD COLUMN adminId INT8;
ALTER TABLE music_complaint ADD COLUMN handleTime INT8;
CREATE INDEX idx_music_correct_music ON music_correct (musicId);
CREATE INDEX idx_music_complaint_state ON music_complaint (state);
CREATE INDEX idx_music_complaint_music ON music_complaint (musicId);
INSERT INTO admin_menu_bar (name, ico, url, parentId, orderNum)
SELECT it.name, NULL, it.url, (SELECT parentId FROM admin_menu_bar WHERE url = '/admin/music_list.html'), it.orderNum
FROM (SELECT '歌曲纠错' AS name, '/admin/music_correct_list.html' AS url, 30 AS orderNum
      UNION ALL SELECT '歌曲投诉', '/admin/music_complaint_list.html', 40) it
WHERE EXISTS (SELECT 1 FROM admin_menu_bar WHERE url = '/admin/music_list.html')
  AND NOT EXISTS (SELECT 1 FROM admin_menu_bar m WHERE m.url = it.url);
INSERT OR IGNORE INTO admin_permission (roleId, menuId)
SELECT 1, id FROM admin_menu_bar WHERE url IN ('/admin/music_correct_list.html', '/admin/music_complaint_list.html');
";

/// 版本9升级到版本10:会员增加用户名(可以代替邮箱登录,不能重复)
const UPGRADE_V10: &str = "
ALTER TABLE user ADD COLUMN name VARCHAR(32);
CREATE UNIQUE INDEX idx_user_name ON user (name);
";

/// 版本10升级到版本11:兑换码增加标签、备注;「歌单列表」菜单从「发现页管理」移到「歌曲管理」
/// 菜单只在还在原来的位置时移动,在「导航菜单」里调整过的不动
const UPGRADE_V11: &str = "
ALTER TABLE vip_code ADD COLUMN tag VARCHAR(10);
ALTER TABLE vip_code ADD COLUMN memo TEXT;
CREATE INDEX idx_vip_code_tag ON vip_code (tag);
UPDATE admin_menu_bar
SET parentId = (SELECT parentId FROM admin_menu_bar WHERE url = '/admin/music_list.html'),
    orderNum = (SELECT IFNULL(MAX(m.orderNum), 0) + 10 FROM admin_menu_bar m
                WHERE m.parentId = (SELECT parentId FROM admin_menu_bar WHERE url = '/admin/music_list.html'))
WHERE url = '/admin/favorite_list.html'
  AND parentId = (SELECT parentId FROM admin_menu_bar WHERE url = '/admin/swiper_list.html')
  AND (SELECT name FROM admin_menu_bar WHERE id = (SELECT parentId FROM admin_menu_bar WHERE url = '/admin/swiper_list.html')) = '发现页管理'
  AND EXISTS (SELECT 1 FROM admin_menu_bar WHERE url = '/admin/music_list.html' AND parentId != 0);
";

/// 版本11升级到版本12:歌单里的歌曲所属的会员改成和歌单一致
/// 以前歌单分配给其他会员、或者会员删除首页正在使用的歌单(归管理员)时,只改了歌单所属的会员
const UPGRADE_V12: &str = "
UPDATE user_music
SET userId = (SELECT f.userId FROM user_favorite f WHERE f.id = user_music.favoriteId)
WHERE userId != (SELECT f.userId FROM user_favorite f WHERE f.id = user_music.favoriteId);
";

/// 版本12升级到版本13:歌曲增加上传人、是否仅自己可见;歌曲文件的MD5不再唯一(不同会员可以各自上传相同的文件)
/// SQLite不能直接去掉唯一约束,重新建表。自增序号也要保留,文件ID是客户端缓存的key,删除过的ID不能再使用
const UPGRADE_V13: &str = "
ALTER TABLE music ADD COLUMN uploadUserId INT8;
ALTER TABLE music ADD COLUMN privateFlag INTEGER NOT NULL default 0;
ALTER TABLE music ADD COLUMN customName INTEGER NOT NULL default 0;
CREATE INDEX idx_music_private ON music (logo) WHERE privateFlag = 1;
CREATE TEMP TABLE music_file_seq AS SELECT seq FROM sqlite_sequence WHERE name = 'music_file';
ALTER TABLE music_file RENAME TO music_file_old;
";

/// 重新建music_file表之后:复制原来的数据,恢复自增序号
const UPGRADE_V13_COPY: &str = "
INSERT INTO music_file (id, musicId, bitRate, sampleRate, dataStartPosition, sampleCount, frameLength, size, format, md5, path)
SELECT id, musicId, bitRate, sampleRate, dataStartPosition, sampleCount, frameLength, size, format, md5, path FROM music_file_old;
DROP TABLE music_file_old;
DELETE FROM sqlite_sequence WHERE name = 'music_file';
INSERT INTO sqlite_sequence (name, seq) SELECT 'music_file', seq FROM music_file_seq;
DROP TABLE music_file_seq;
";

/// 版本13升级到版本14:去掉deleteFlag的索引,改成只包含已删除歌曲的索引
/// 原来的索引让SQLite在查询歌单的歌曲时先找出所有没删除的歌曲(几乎整个曲库),推荐歌单的接口要几十秒
const UPGRADE_V14: &str = "
DROP INDEX IF EXISTS idx_music_delete;
CREATE INDEX idx_music_deleted ON music (deleteTime) WHERE deleteFlag = 1;
";

/// 版本14升级到版本15:会员增加播放歌曲的次数(以前的播放没有按会员记录,从0开始统计)
const UPGRADE_V15: &str = "
ALTER TABLE user ADD COLUMN playCount INT8 NOT NULL default 0;
";

/// 全新安装时的初始数据(菜单、超级管理员角色)
const INIT_DATA_FILE: &str = "init_data.sql";

/// 获取数据目录下的数据库文件路径
pub fn db_path(data_dir: &str) -> PathBuf {
    Path::new(data_dir).join(DB_FILE_NAME)
}

/// 全局数据库连接池
static DB_CONN: OnceLock<SqlitePool> = OnceLock::new();

/// 获取连接池
pub fn get() -> SqlitePool {
    DB_CONN.get().unwrap().clone()
}

/// 获取一个数据库操作上下文
pub fn get_context() -> DbContext {
    DbContext::new(DB_CONN.get().unwrap().clone())
}

/// 连接参数
fn connect_options(db_path: &Path) -> SqliteConnectOptions {
    //直接传文件路径,不拼接成URL,路径里有?、#等字符时也能正常打开
    SqliteConnectOptions::new()
        .filename(db_path)
        .create_if_missing(true)
        //WAL模式:多个读者,较少写者的场景(如Web服务器)
        .journal_mode(SqliteJournalMode::Wal)
        //数据库被锁时的等待时间
        .busy_timeout(Duration::from_secs(10))
}

/// 初始化数据库连接和表结构
/// - data_dir 数据目录,数据库文件保存在该目录下
pub async fn init(data_dir: &str) {
    //SQLite不会自动创建目录,先确保数据目录存在
    std::fs::create_dir_all(data_dir).unwrap();
    let db_path = db_path(data_dir);
    eprintln!("-->数据库初始化中...");
    init_pool(&db_path);
    upgrade(true).await.unwrap_or_else(|it| {
        eprintln!("-->数据库初始化失败: {}", it);
        std::process::exit(1);
    });
    eprintln!("-->数据库初始化完成。");
}

/// 在指定文件建库(建表并写入初始数据),数据迁移工具使用
pub async fn init_file(db_path: &Path) -> Result<(), Box<dyn Error>> {
    init_pool(db_path);
    upgrade(true).await
}

/// 编译期初始化数据库(仅建表),供build.rs生成DAO和sqlx宏检查sql语句使用
pub async fn init_build(db_path: &Path) {
    //每次都重新建库,保证表结构和ddl一致
    let _ = std::fs::remove_file(db_path);
    init_pool(db_path);
    upgrade(false).await.unwrap();
}

/// 初始化全局连接池
fn init_pool(db_path: &Path) {
    DB_CONN
        .set(
            SqlitePoolOptions::new()
                .max_connections(20)
                .connect_lazy_with(connect_options(db_path)),
        )
        .unwrap();
}

/// 数据库升级
/// - with_init_data 全新建库时是否写入初始数据(编译期的数据库不需要)
async fn upgrade(with_init_data: bool) -> Result<(), Box<dyn Error>> {
    let mut conn = get().acquire().await?;
    let version: i64 = sqlx::query_scalar("PRAGMA USER_VERSION")
        .fetch_one(&mut *conn)
        .await
        .unwrap_or(0);
    if version == 0 {
        //建表和初始数据在一个事务里完成,中途失败时下次启动重新建
        let mut tx = (&mut *conn).begin().await?;
        for sql_file in SQL_FILES {
            execute_sql_file(&mut tx, sql_file).await?;
        }
        if with_init_data {
            execute_sql_file(&mut tx, INIT_DATA_FILE).await?;
        }
        tx.commit().await?;
    } else {
        //每个版本的升级在一个事务里完成,中途失败时不会只升级一半
        if version < 2 {
            let mut tx = (&mut *conn).begin().await?;
            sqlx::raw_sql(UPGRADE_V2).execute(&mut *tx).await?;
            tx.commit().await?;
        }
        if version < 3 {
            let mut tx = (&mut *conn).begin().await?;
            sqlx::raw_sql(UPGRADE_V3).execute(&mut *tx).await?;
            execute_sql_file(&mut tx, "music_video.sql").await?;
            tx.commit().await?;
        }
        if version < 4 {
            let mut tx = (&mut *conn).begin().await?;
            sqlx::raw_sql(UPGRADE_V4).execute(&mut *tx).await?;
            tx.commit().await?;
        }
        if version < 5 {
            let mut tx = (&mut *conn).begin().await?;
            sqlx::raw_sql(UPGRADE_V5).execute(&mut *tx).await?;
            tx.commit().await?;
        }
        if version < 6 {
            let mut tx = (&mut *conn).begin().await?;
            sqlx::raw_sql(UPGRADE_V6).execute(&mut *tx).await?;
            tx.commit().await?;
        }
        if version < 7 {
            let mut tx = (&mut *conn).begin().await?;
            sqlx::raw_sql(UPGRADE_V7).execute(&mut *tx).await?;
            tx.commit().await?;
        }
        if version < 8 {
            let mut tx = (&mut *conn).begin().await?;
            sqlx::raw_sql(UPGRADE_V8).execute(&mut *tx).await?;
            execute_sql_file(&mut tx, "vip_code.sql").await?;
            tx.commit().await?;
        }
        if version < 9 {
            let mut tx = (&mut *conn).begin().await?;
            sqlx::raw_sql(UPGRADE_V9).execute(&mut *tx).await?;
            tx.commit().await?;
        }
        if version < 10 {
            let mut tx = (&mut *conn).begin().await?;
            sqlx::raw_sql(UPGRADE_V10).execute(&mut *tx).await?;
            tx.commit().await?;
        }
        if version < 11 {
            let mut tx = (&mut *conn).begin().await?;
            sqlx::raw_sql(UPGRADE_V11).execute(&mut *tx).await?;
            tx.commit().await?;
        }
        if version < 12 {
            let mut tx = (&mut *conn).begin().await?;
            sqlx::raw_sql(UPGRADE_V12).execute(&mut *tx).await?;
            tx.commit().await?;
        }
        if version < 13 {
            let mut tx = (&mut *conn).begin().await?;
            sqlx::raw_sql(UPGRADE_V13).execute(&mut *tx).await?;
            execute_sql_file(&mut tx, "music_file.sql").await?;
            sqlx::raw_sql(UPGRADE_V13_COPY).execute(&mut *tx).await?;
            tx.commit().await?;
        }
        if version < 14 {
            let mut tx = (&mut *conn).begin().await?;
            sqlx::raw_sql(UPGRADE_V14).execute(&mut *tx).await?;
            tx.commit().await?;
        }
        if version < 15 {
            let mut tx = (&mut *conn).begin().await?;
            sqlx::raw_sql(UPGRADE_V15).execute(&mut *tx).await?;
            tx.commit().await?;
        }
    }

    //设置数据库版本号(版本号没变时不写库)
    if version != VERSION as i64 {
        sqlx::query(&(format!("PRAGMA USER_VERSION = {}", VERSION)))
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// 执行一个建表文件
async fn execute_sql_file(conn: &mut SqliteConnection, sql_file: &str) -> Result<(), Box<dyn Error>> {
    let Some(sql_mbed) = Assets::get(sql_file) else {
        return Err(From::from(format!("{} not found", sql_file)));
    };
    let sql_str = std::str::from_utf8(sql_mbed.data.as_ref())?;
    sqlx::raw_sql(sql_str).execute(&mut *conn).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 版本12的数据库升级到版本13:数据和自增序号不变,老歌曲都是公开的,允许相同的MD5
    #[tokio::test]
    async fn upgrade_v13() {
        let path = std::env::temp_dir().join(format!("dairo-music-upgrade-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        init_pool(&path);
        let pool = get();
        sqlx::raw_sql(
            "
            CREATE TABLE music (id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, name VARCHAR(300), logo VARCHAR(512),
                deleteFlag INTEGER NOT NULL default 0, deleteTime INT8);
            CREATE INDEX idx_music_delete ON music (deleteFlag);
            CREATE TABLE user (id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, date INT8 NOT NULL, name VARCHAR(32) UNIQUE);
            INSERT INTO user (date) VALUES (0);
            CREATE TABLE music_file (
                id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, musicId INT8 NOT NULL, bitRate INTEGER, sampleRate INTEGER,
                dataStartPosition INTEGER, sampleCount INTEGER, frameLength INTEGER, size INT8 NOT NULL, format VARCHAR(10) NOT NULL,
                md5 VARCHAR(32) UNIQUE, path VARCHAR(512) NOT NULL, UNIQUE (musicId, bitRate));
            INSERT INTO music (name) VALUES ('a');
            INSERT INTO music_file (id, musicId, bitRate, size, format, md5, path) VALUES (5, 1, 128, 10, 'mp3', 'x', '/a'), (9, 1, 320, 20, 'mp3', 'y', '/b');
            DELETE FROM music_file WHERE id = 9;
            PRAGMA USER_VERSION = 12;
            ",
        )
        .execute(&pool)
        .await
        .unwrap();
        upgrade(true).await.unwrap();

        let (private_flag, user_id): (i64, Option<i64>) = sqlx::query_as("select privateFlag, uploadUserId from music").fetch_one(&pool).await.unwrap();
        assert_eq!((private_flag, user_id), (0, None));
        let file: (i64, i64, String, String) = sqlx::query_as("select id, bitRate, md5, path from music_file").fetch_one(&pool).await.unwrap();
        assert_eq!(file, (5, 128, "x".to_string(), "/a".to_string()));

        //相同的MD5可以再添加,删除过的文件ID不再使用
        sqlx::query("INSERT INTO music_file (musicId, bitRate, size, format, md5, path) VALUES (2, 128, 10, 'mp3', 'x', '/c')").execute(&pool).await.unwrap();
        let id: i64 = sqlx::query_scalar("select max(id) from music_file").fetch_one(&pool).await.unwrap();
        assert_eq!(id, 10);

        //同一首歌的同一个音质还是只能有一个文件
        assert!(sqlx::query("INSERT INTO music_file (musicId, bitRate, size, format, md5, path) VALUES (2, 128, 10, 'mp3', 'z', '/d')").execute(&pool).await.is_err());

        //版本14:deleteFlag的索引换成只包含已删除歌曲的索引
        let indexes: Vec<String> = sqlx::query_scalar("select name from sqlite_master where type = 'index' and tbl_name = 'music' and name like 'idx_music_delete%'")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(indexes, vec!["idx_music_deleted".to_string()]);

        //版本15:老会员的播放次数从0开始,新字段在最后
        let play_count: i64 = sqlx::query_scalar("select playCount from user").fetch_one(&pool).await.unwrap();
        assert_eq!(play_count, 0);
        let last: String = sqlx::query_scalar("select name from pragma_table_info('user') order by cid desc limit 1").fetch_one(&pool).await.unwrap();
        assert_eq!(last, "playCount");
        let _ = std::fs::remove_file(&path);
    }
}
