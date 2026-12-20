# DairoMUSIC 客户端接口

客户端(App)调用的接口。后台管理页面使用的 `/admin/api/**` 不在本文档内。

## 通用约定

- 所有客户端接口都在 `/api/` 下。读取用 `GET`,修改用 `POST`,删除用 `DELETE`。
- 参数可以放在 URL 参数里,也可以用 `application/x-www-form-urlencoded` 放在请求体里。参数名使用驼峰(`deviceId`),下划线写法(`device_id`)也可以。
- 除了标注"不需要登录"的接口,都需要在请求头里带上登录票据:`Authorization: Bearer <token>`。
- 成功:HTTP 200,响应体直接是 JSON(没有 `{code,msg,data}` 包装)。没有返回值的接口响应体为 `null`。
- 失败:按 HTTP 状态码区分
  | 状态码 | 说明 | 响应体 |
  |---|---|---|
  | 400 | 参数格式错误 | JSON `{"code":2,"msg":"表单验证失败","data":{"字段名":["错误信息"]}}` |
  | 401 | 没有登录、票据无效、账号已注销 | 空,客户端回到登录页 |
  | 403 | 账号被禁用、没有权限 | 文本 |
  | 404 | 数据不存在 | 空 |
  | 500 | 业务错误 | 一般是文本,直接显示给用户;`code=2` 的 JSON 表示表单字段错误,格式同400 |
- 时间都是毫秒时间戳;图片、歌曲文件都是可以直接访问的完整地址。
- 密码直接传明文(请使用 HTTPS),服务端加盐哈希保存。
- 客户端标识 `clientFlag`:0:WEB 1:Android 2:IOS 3:Windows 4:Mac 5:Linux

## 公共(不需要登录)

### GET /api/common/config
服务器的公开配置,客户端选择服务器时调用,也可以用来判断地址是否是 DairoMUSIC 服务器。
```json
{"serverId": "yxgqqjil9wcsyegvhrvetc1d7rehujy5", "version": "2.0.0", "allowRegister": true, "allowSaveAlbum": false, "allowSendFile": true, "videoEnable": true}
```
- `serverId`:服务器唯一标识,服务器第一次启动时生成,之后不会改变。服务器的域名、端口变了也不变,客户端可以用来区分不同服务器的缓存。
- `allowRegister` 为 false 时隐藏注册和"免注册使用"。
- 下载(APP内下载)始终允许,没有开关:下载的文件只保存在APP里,和缓存一样;能下载的音质、清晰度和能播放的一样(见「VIP」)。下载时从歌曲的 `files`、视频的 `original` / `smooth` 里选择。
- `allowSaveAlbum`:是否允许把下载的视频保存到相册(后台"系统配置"里设置)。为 false 时下载视频不显示保存到相册的选项。
- `allowSendFile`:是否允许把下载好的歌曲、视频文件发送到APP外面(隔空投送、其他APP等;后台"系统配置"里设置,默认允许)。为 false 时隐藏歌曲的「发送歌曲文件」和视频下载时的「发送文件」。
- 保存到相册、发送文件都是把文件带到APP外面,开启了VIP功能时只有VIP可以使用:是否可以使用 = 后台开关(`allowSaveAlbum` / `allowSendFile`)为 true **并且**(`vip.enable` 为 false **或者** `vip.isVip` 为 true)。
- 发送的是已经下载到本地的文件(下载时选择的音质、清晰度),发送时不用再选择。
- `videoEnable`:服务器是否开启了视频采集(后台启用歌曲采集,并且"系统配置"里开启了视频)。为 false 时服务器不会再采集和转码视频,`/api/music/video` 返回的采集中、转码中的视频会一直停在这个状态,客户端不要轮询,提示"该歌曲没有视频或服务器未开启视频采集功能";已经转码好的视频照常播放。

### GET /api/app_version/check
检查更新。参数:`clientFlag`(客户端标识,和登录时的编号一致)、`versionCode`(当前版本号)。没有新版本时返回 `null`。
```json
{"versionName": "1.3.2", "versionCode": 4, "installType": 2, "instruction": "更新说明", "url": "下载地址"}
```
`installType`:1:手动安装 2:弹框提示,后台下载 3:强制更新,后台下载

### POST /api/email/send_code
发送邮箱验证码。参数:`email`、`type`(`register`:注册 `reset_pwd`:重置密码 `bind_email`:绑定邮箱)。
- 同一个邮箱1分钟内只能发送一次,验证码10分钟内有效,只能使用一次,输错5次作废。
- `reset_pwd` 时邮箱没有注册也返回成功(不发送邮件)。

## 账号

登录类接口(`temp_login`、`login`、`register`)都需要设备信息:`deviceId`(设备唯一标识,1~64位)、`clientFlag`、`clientVersion`(整数版本号)。同一台设备只保留一条登录记录。返回:
```json
{"token": "登录票据", "user": {会员信息}}
```
会员信息:
```json
{"id": 1, "email": "邮箱,临时会员、只有用户名的会员为null", "name": "用户名,没有时为null", "nick": "昵称", "logo": "头像地址", "isTemp": false, "isFriend": false, "playCount": 1234,
 "vip": {"enable": true, "isVip": true, "forever": false, "expireTime": 1798084286000}}
```
`isFriend` 为信任会员(后台设置):纠错直接生效,可以查看、修改歌曲的审核状态,见下面的"信任会员"。`playCount` 为会员播放歌曲的次数,`POST /api/music/play` 计入的次数都会加上(见下面的"播放次数"),老会员从0开始统计。`vip` 见下面的"VIP"。

| 接口 | 需要登录 | 参数 | 说明 |
|---|---|---|---|
| `POST /api/user/temp_login` | 否 | 设备信息 | 免注册使用,每台设备对应一个临时会员,同一台设备再次调用时找回同一个会员。关闭注册时不能创建新的临时会员 |
| `POST /api/user/login` | 否 | `account`、`pwd`、设备信息 | 用邮箱或者用户名登录(`account` 里有 `@` 的按邮箱查找,否则按用户名,用户名不区分大小写)。老的参数名 `email` 仍然可以使用。连续输错密码会被限制10分钟 |
| `POST /api/user/register` | 否 | `email`、`pwd`(6~32位)、`code`、设备信息 | 注册,注册后直接登录 |
| `POST /api/user/reset_pwd` | 否 | `email`、`code`、`pwd` | 重置密码,所有设备需要重新登录 |
| `POST /api/user/bind_email` | 是 | `email`、`code`、`pwd` | 绑定邮箱,返回会员信息。临时会员(`isTemp` 为 true):绑定后成为正式会员,歌单都保留,`pwd` 是新的登录密码。只有用户名的会员(`isTemp` 为 false 并且 `email` 为 null):`pwd` 是当前的登录密码,用来确认身份,密码不变 |
| `GET /api/user/info` | 是 | | 会员信息 |
| `POST /api/user/edit` | 是 | `nick` | 修改昵称 |
| `POST /api/user/avatar` | 是 | multipart:`file` | 上传头像(JPG/PNG/WEBP),返回头像地址。不限制图片大小,客户端不需要裁切、压缩,服务端居中裁切成正方形并缩小到800x800 |
| `POST /api/user/modify_pwd` | 是 | `oldPwd`、`pwd` | 修改密码,其他设备需要重新登录 |
| `POST /api/user/unregister` | 是 | `pwd`(免注册会员不用传) | 注销账号,注销后邮箱可以重新注册。免注册会员(`isTemp` 为 true)也可以注销,注销后同一台设备再次免注册使用时是新的会员。会员的私有歌曲一起删除(30天之后彻底删除,不能找回);公开的歌曲保留,不再属于任何会员。VIP也会失去 |
| `DELETE /api/user/logout` | 是 | | 退出登录 |

## 歌曲

所有返回歌曲的接口都使用这个结构:
```json
{
  "id": 82659,
  "name": "晴天",
  "artist": "周杰伦",
  "album": "叶惠美",
  "logo": "封面地址",
  "duration": 269000,
  "videoState": 2,
  "playCount": 128,
  "favoriteId": 1,
  "isMine": false,
  "isPublic": true,
  "isUnavailable": false,
  "files": [
    {
      "id": 203337, "md5": "文件的MD5,老数据可能为null",
      "bitRate": 128, "sampleRate": 44100, "dataStartPosition": null, "sampleCount": null, "frameLength": null,
      "size": 4560446, "format": "mp3", "url": "播放地址(支持断点续传)", "vipOnly": false
    },
    {
      "id": 203338, "md5": "...",
      "bitRate": 320, "sampleRate": 44100, "dataStartPosition": null, "sampleCount": null, "frameLength": null,
      "size": 11401115, "format": "mp3", "url": "播放地址(支持断点续传)", "vipOnly": false
    }
  ],
  "collect": {
    "platform": "YT", "extra": "采集参数", "url": "采集平台的播放地址",
    "videoUrl": "采集平台的视频预览地址", "videoInfoUrl": "视频预览的采集进度地址"
  }
}
```
- `artist`、`album` 可能为 null,由客户端决定显示什么。
- `favoriteId` 只有歌单里的歌曲才有。
- `playCount` 播放次数,只有搜索结果(`/api/music/search`)里曲库的歌曲才有。
- `auditState` 审核状态,只有信任会员调用 `/api/music/detail` 时才有,其他情况没有这个字段。见下面的"信任会员"。
- `isMine` 是不是自己上传的;`isPublic` 是否公开,false 表示仅上传人自己可见。见下面的"上传的歌曲"。
- `isUnavailable` 为 true 表示作者现在没有公开这首歌,不能播放,提示"作者未公开该歌曲"。所有歌曲都有这个字段,其他情况为 false。见下面的"上传的歌曲"。
- `files` 是这首歌所有音质的文件,按 `bitRate` 从低到高排序(相同时按 `id`);空数组表示还没有采集完成,可以用 `collect.url` 播放。
- 文件的 `bitRate`、`sampleRate` 是文件的真实比特率(kbps)、采样率,例如无损文件的 `bitRate` 可能是852、3401,不是固定值。
- 文件的 `vipOnly` 为 true 表示只有VIP才能听,这时 `url` 为 null。见下面的"VIP"。
- 文件的 `id` 是文件ID,不会改变,可以用来做缓存的key(DairoDFS的地址变了也不影响)。
- `videoState` 视频状态:0 未采集,1 采集中,2 有视频,3 没有视频(YouTube上只有一张图片),4 后台删除了视频,5 采集失败。3、4 表示没有视频;0、1、5 还不确定,打开视频页时调用 `/api/music/video`。采集平台的搜索结果(`id` 为0)固定为0。
- `collect.videoUrl`、`collect.videoInfoUrl`:没有启用视频采集时为 null。见下面的"视频"。
- 无损按 `format` 判断:`flac`、`wav`、`ape` 是无损,其他格式(包括 `m4a`)都不是无损,和 `bitRate` 无关。
- 比较音质时,无损文件的音质按999算,其他文件按 `bitRate` 算。由客户端按"播放音质"设置从 `files` 里选择文件:
  - 设置为无损时:有无损文件就用无损文件(有多个时用 `bitRate` 最高的),没有时用音质最高的文件。
  - 设置为其他音质时:从非无损文件里选 `bitRate` 不超过设置的最高的文件;没有时用音质最低的文件。
  - 歌曲的最高音质也按这个规则取(有无损文件时就是无损),不要直接取 `files` 的最后一个。

| 接口 | 参数 | 说明 |
|---|---|---|
| `GET /api/music/search` | `key` | 搜索歌曲:曲库和采集平台同时搜索,结果混合在一起返回,见下面的"搜索" |
| `GET /api/music/search_collect` | `key` | 已经合并到 `search`,固定返回空数组(保留给老版本的客户端) |
| `GET /api/music/detail` | `id` | 歌曲详情;信任会员多返回 `auditState` |
| `GET /api/music/video` | `id` | 歌曲视频,见下面的"视频" |
| `GET /api/music/lrc` | `id` | 歌词列表 `[{id, musicId, title, lrc, agreeCount, disagreeCount, state, source}]` |
| `POST /api/music/play` | `ids` | 提交播放记录,见下面的"播放次数" |
| `POST /api/music/collect` | `name`、`logo`、`platform`、`extra` | 采集平台的歌曲加入曲库,返回歌曲ID(已经加入过时直接返回) |
| `POST /api/music/correct` | `id`、`name`、`artist`、`album` | 纠错,只提交要修改的字段。信任会员提交的直接生效,其他会员的等后台处理 |
| `POST /api/music/audit` | `id`、`auditState` | 信任会员审核歌曲,见下面的"信任会员" |
| `POST /api/music/complaint` | `id`、`content` | 投诉 |
| `GET /api/music/complaint_samples` | | 投诉理由的选项 |
| `GET /api/music/upload/by_md5` | `md5` | 已经有这个文件时返回歌曲ID,没有时404。只匹配公开的歌曲和自己的私有歌曲(不包括已删除的),自己上传的优先 |
| `POST /api/music/upload` | URL参数:`name`(带扩展名的文件名,必填)、`isPublic`、`title`、`artist`、`album`;请求体直接放文件内容 | 上传本地歌曲(mp3、flac、wav、ape、m4a、aac、ogg、wma,500MB以内),返回歌曲ID。后台处理完成之前 `files` 为空数组 |
| `POST /api/music/upload/visibility` | `id`、`isPublic` | 修改自己上传的歌曲是否公开 |
| `POST /api/music/upload/delete` | `id` | 删除自己上传的歌曲 |

## 搜索

`GET /api/music/search` 同时搜索曲库和采集平台,混合在一起返回:
- 曲库的结果最多30条,按匹配程度排序(歌名或歌手包含关键词,或者包含按空格、横线拆开的词)。
- 采集平台的结果 `id` 为0,没有 `files`,播放用 `collect.url`;要加入歌单时先调用 `/api/music/collect` 得到歌曲ID。已经在曲库结果里的歌曲不会重复出现。
- 排列方式:前5条是曲库的结果,之后采集平台、曲库的结果交替排列(第6条是采集平台的,第7条是曲库的,第8条是采集平台的……),一边没有了时剩下的接在后面。
- 要等采集平台搜索完成才返回(最多10秒左右);采集平台搜索失败、没有启用采集、测试账号时只返回曲库的结果。

## 上传的歌曲

会员上传的歌曲可以公开,也可以仅自己可见(私有)。

- **isPublic**:只能是 `true` 或 `false`,其他值返回400。`false`:仅自己可见。**不传时是公开**(老的客户端没有这个参数,保持原来的行为),新的客户端要每次都明确传。
- **title、artist、album**:歌名最长300个字,歌手、专辑最长128个字,超过时返回字段错误(`code=2`)。指定了就用指定的;没有指定时使用文件里的信息,文件里也没有时用文件名做歌名。
- **私有歌曲只有上传人能用**:搜索、详情、歌词、视频、歌单、添加到歌单、分享页、按MD5查询等,别人访问时和歌曲不存在一样(信任会员也一样)。管理员在后台可以看到。
- **公开的歌曲**按原来的规则审核:待审核的也可以搜索到,被拒绝的搜索不到。改成私有再改回公开,审核状态不变。
- **修改、删除**只能操作自己上传的歌曲:公开的歌曲但不是自己上传的返回403;别人的私有歌曲、不存在的歌曲返回404。
- **改成私有之后**,已经收藏的人自己的歌单里(`/api/favorite/musics`、`/api/favorite/all_musics`)继续返回这首歌,`isUnavailable` 为 true:歌名、歌手、专辑、封面照常返回,`files` 为空数组,`collect` 为 null,`videoState` 为3。`/api/music/detail` 也返回同样的结构(歌曲不在自己的歌单里时404)。其他接口(搜索、添加到歌单、歌词、视频、分享页)仍按不存在处理,首页的歌单里别人也看不到。可以从歌单移除,移除之后不能再添加。改回公开之后自动恢复。
- **删除之后**,所有人的歌单里都看不到这首歌。
- **删除**会从自己的歌单里移除;和后台删除一样先标记为删除,30天之后自动彻底删除。
- **相同的文件**:不同会员可以各自上传,互不影响。后台处理时,公开的上传会合并到曲库里相同的公开歌曲(不是会员上传的),合并之后 `isMine` 为 false;自己上传的相同文件,公开范围也相同时合并成一首。合并之后原来的歌曲ID不再存在,歌单里的会自动换成合并后的歌曲。
- 以前(没有记录上传人的版本)上传的歌曲,`isMine` 都是 false,都是公开的。
- 文件的播放地址不需要登录:地址里有随机的文件名,猜不到,但是拿到地址的人都可以播放。歌曲改成私有之后,以前拿到的地址仍然有效。

## 信任会员

会员信息里 `isFriend` 为 true 的是信任会员,由后台设置。只有信任会员才有下面的功能,对其他会员要隐藏:

- **纠错直接生效**:`POST /api/music/correct` 提交之后歌曲信息马上修改,不需要后台处理。
- **查看审核状态**:`GET /api/music/detail` 多返回 `auditState`(0 待审核,1 通过,2 拒绝)。其他接口返回的歌曲没有这个字段,歌曲信息页要显示审核状态时请调用详情接口。
- **审核歌曲**:`POST /api/music/audit`,参数 `id`、`auditState`(0、1、2)。不是信任会员时返回403;歌曲不存在时返回404。

被拒绝(`auditState` 为2)的歌曲,所有人从曲库都搜索不到,已经在歌单里的不受影响。

## 播放次数

一首歌**自然播放到结尾**算一次,调用 `POST /api/music/play` 让播放次数加1。

- `ids`:播放完成的歌曲ID,逗号分隔,同一首歌播放了几次就出现几次,例如 `12,12,35`。一次最多500个。
- 单曲循环时每播放完一遍都算一次。手动切歌、拖动进度条跳到结尾不算。
- 离线播放(播放已下载的歌曲)也要计数:播放完成时先保存到本地的待提交记录(要保存到磁盘,退出APP不能丢),然后提交,成功之后清除;提交失败(没有网络)时保留,下次播放完成、或者恢复网络、启动APP时再一起提交。在线和离线用同一套逻辑。
- 采集平台的搜索结果(`id` 为0,还没有加入曲库)不计,不需要提交。
- 不存在、已经删除的歌曲ID会被忽略,不会报错。接口返回成功就可以清除本地的记录。
- 计入的次数同时加到会员的播放次数(会员信息里的 `playCount`)。

## 视频

只有采集平台(YouTube)的歌曲有视频。服务器采集最高规格的原画(VP9、AV1等iPhone不能直接播放的编码转码成HEVC),原画的短边高于480或帧率高于25时,再转码一个480p 25fps的H.264流畅版(短边不到480的不放大,只降帧率)。所有视频都是mp4(faststart,可以边下边播),支持断点续传。

### GET /api/music/video?id=
曲库里的歌曲的视频。还没有采集过(老的歌曲)、或者采集失败超过1小时时,调用这个接口会开始采集,返回 `state=1`。采集、转码过程中每隔3秒调用一次,直到可以播放。
```json
{
  "state": 2,
  "original": {
    "id": 12, "quality": 1, "state": 1, "width": 3840, "height": 2160, "codec": "hevc",
    "bitRate": 14400, "frameRate": 30, "duration": 223488, "size": 402653184, "md5": "...", "url": "播放地址", "vipOnly": false
  },
  "smooth": {"id": 13, "quality": 2, "state": 0, "width": 0, "height": 0, "codec": null, "...": "...", "url": null}
}
```
- `state` 和歌曲的 `videoState` 相同。只有 `state=2` 时才有 `original`、`smooth`。
- 视频文件的 `state`:0 转码中,1 可以播放,2 转码失败。可以播放时才有 `url`。
- 先转码流畅版,再处理原画。`original`、`smooth` 在 `state=2` 时都不为 null;原画不高于480p 25fps时没有单独的流畅版,`smooth` 和 `original` 是同一个文件(`id` 相同)。
- 缓存、下载的key用视频文件的 `id`。
- 视频文件的 `vipOnly` 为 true 表示只有VIP才能看,这时 `url` 为 null。见下面的"VIP"。

### 还没有收藏的歌曲(搜索结果)
采集平台的搜索结果(`id` 为0)只能播放预览版(iPhone能直接播放的最高规格,一般是1080p H.264),直接访问采集服务,不需要token:
1. `GET collect.videoInfoUrl` 返回纯文本:正好是 `OK` 表示可以播放;以"采集失败"开头表示失败;其他是进度文字。第一次请求时采集服务开始下载。
2. 返回 `OK` 后播放 `collect.videoUrl`。

采集服务的缓存保留24小时;加入曲库(`POST /api/music/collect`)时服务器同时开始采集视频。

## VIP

后台"系统配置"里可以开启VIP功能(默认关闭)。开启之后,不是VIP的会员只能听、下载标准音质的歌曲和流畅版的视频,不能发送文件、保存到相册。会员用兑换码(卡号+卡密,后台生成)成为VIP。

### VIP状态
会员信息(登录接口的返回值、`GET /api/user/info`)里的 `vip`:
```json
{"enable": true, "isVip": true, "forever": false, "expireTime": 1798084286000}
```
- `enable`:VIP功能对这个会员是否生效。为 false 时所有人都没有限制,客户端**不显示任何VIP相关的内容**(兑换入口、VIP标记、到期时间)。后台没有开启VIP功能、或者是应用市场审核用的测试会员时为 false。
- `isVip`:现在是否VIP。
- `forever`:是否永久VIP,到期时间显示"永久"。
- `expireTime`:VIP到期时间(毫秒)。0 表示从来不是VIP;小于当前时间表示已经到期;`forever` 为 true 时没有意义。
- VIP状态会变化(到期、兑换、后台修改),启动APP、回到前台、打开"我的"页面时调用 `GET /api/user/info` 刷新。服务器按请求时的状态判断,到期之后返回的数据马上就有限制。

### 非VIP的限制(`enable` 为 true 并且 `isVip` 为 false)
- **歌曲**:`files` 还是返回所有音质的文件,但是只有第一个(最低音质,即标准音质)有 `url`,其他文件 `url` 为 null、`vipOnly` 为 true。音质选项上可以给 `vipOnly` 的文件显示VIP标记,选择时提示需要VIP。播放、缓存时只从有 `url` 的文件里选择。
- **视频**:`/api/music/video` 的 `original` 的 `url` 为 null、`vipOnly` 为 true,只能看 `smooth`。没有单独的流畅版(`smooth` 和 `original` 是同一个文件)、或者流畅版转码失败时,原画可以看。
- **下载**:可以下载,但是和播放一样只能选择有 `url` 的文件(标准音质的歌曲、流畅版的视频),`vipOnly` 的文件显示VIP标记,选择时提示需要VIP。
- **发送文件、保存到相册**:不能使用,隐藏入口(或者点击时提示需要VIP)。后台关闭了 `allowSendFile` / `allowSaveAlbum` 时VIP也不能使用。
- **已经下载、缓存的文件不受限制**:VIP到期之后,以前下载、缓存的高音质歌曲和原画视频可以继续播放。本地有文件(按文件 `id` 查找)时直接播放本地文件,不看 `url` 和 `vipOnly`。
- 采集平台的搜索结果(`id` 为0,用 `collect.url` 播放)没有限制。

### POST /api/vip/redeem
兑换VIP。参数:`cardNo`(卡号,16位数字,可以带空格或横线)、`cardPwd`(卡密,不区分大小写)、`confirm`(可选,1:已经确认)。返回:
```json
{"needConfirm": false, "message": "兑换成功,VIP有效期到2026-12-14", "vip": {"enable": true, "isVip": true, "forever": false, "expireTime": 1798084286000}}
```
- `needConfirm` 为 false:兑换成功,显示 `message`,用 `vip` 更新本地的VIP状态。
- `needConfirm` 为 true:**兑换码还没有被使用**。会员已经是永久VIP,兑换没有实际效果,只会消耗兑换码。弹框显示 `message` 让会员确认,确认之后带上 `confirm=1` 再提交一次;取消就不再提交。
- 不是VIP、或者VIP已经到期时从现在开始计算;已经是VIP时在到期时间上累加,累加之后超过后台设置的最长年数(默认2年)时返回错误,兑换码不会被使用。永久的兑换码兑换之后成为永久VIP。
- 失败时返回错误(HTTP 500,响应体是提示文字,直接显示):卡号或卡密不正确、已经被使用、已经作废、已经过期、超过最长年数、VIP功能没有开启。没有填写卡号、卡密时是字段错误(`code=2`)。
- 同一个会员1小时内输错10次之后,1小时内不能再兑换。

## 歌单

歌单结构:
```json
{"id": 1, "name": "我喜欢的音乐", "description": null, "logo": "封面地址", "isLike": true, "musicCount": 130, "isMine": true}
```
- `isLike` 为"我喜欢"歌单,不能删除、不能改名,`logo` 为 null,客户端显示固定的图标。
- `musicCount` 和 `/api/favorite/musics` 实际返回的条数一致(不包括已删除的歌曲)。
- 没有上传封面时,`logo` 自动使用最近添加的歌曲的封面。
- 只能查看自己的歌单,以及首页推荐、轮播里的歌单。

| 接口 | 参数 | 说明 |
|---|---|---|
| `GET /api/favorite/list` | | 我的歌单,按排序 |
| `GET /api/favorite/detail` | `id` | 歌单详情 |
| `POST /api/favorite/add` | `name` | 新建歌单,返回歌单ID |
| `POST /api/favorite/edit` | `id`、`name`、`description` | 修改歌单 |
| `POST /api/favorite/logo` | multipart:`id`、`file` | 上传封面(JPG/PNG/WEBP),返回封面地址。不限制图片大小,客户端不需要裁切、压缩,服务端居中裁切成正方形并缩小到800x800 |
| `DELETE /api/favorite/delete` | `id` | 删除歌单。首页(推荐分组、轮播)正在使用的歌单不会真正删除,只是不再属于这个会员(从"我的歌单"里消失,首页继续显示) |
| `POST /api/favorite/sort` | `ids`(排好序的歌单ID,逗号分隔) | 歌单排序 |
| `GET /api/favorite/musics` | `id` | 歌单里的歌曲,最近添加的在前面 |
| `GET /api/favorite/all_musics` | | 我所有歌单里的歌曲 |
| `POST /api/favorite/add_music` | `favoriteId`、`musicId` | 添加歌曲到歌单 |
| `DELETE /api/favorite/remove_music` | `favoriteId`、`musicId` | 从歌单删除歌曲 |

## 首页

### GET /api/home/swiper
轮播 `[{id, name, image, type, data}]`。`type`:1:推荐的歌单(`data`为歌单ID) 2:推荐单曲(`data`为歌曲ID) 3:拨打电话 4:跳转网页

### GET /api/home/useful
推荐歌单分组 `[{name, type, favorites:[歌单]}]`。`type`:1:表格显示 2:横向滚动。表格每行显示几个由客户端决定。
歌单是后台从会员的歌单里选出来的,由所属的会员维护:歌单的 `isMine` 为 true 时当前会员可以编辑,否则只能查看。

## 其他

| 接口 | 参数 | 说明 |
|---|---|---|
| `POST /api/feedback/add` | `content`、`clientFlag` | 意见反馈,返回给用户看的提示文字 |

## 公开页面(不需要登录)

| 地址 | 说明 |
|---|---|
| `/share/music.html?id=歌曲ID` | 歌曲分享页,可以在线播放和下载 |
| `/download.html` | App下载页 |
| `GET /api/public/music?id=` | 分享页使用的歌曲信息 |
| `GET /api/public/download_info` | 下载页使用的信息 |

## 开发测试

服务端以 `--mock-email` 启动时(只用于开发和测试),验证码不发送邮件,并且不限制同一个邮箱的发送间隔。自动测试可以从本机获取验证码:

### GET /api/dev/email_code
参数:`email`。返回这个邮箱最近一次发送的、还有效的验证码,没有时返回 `null`。
```json
{"type": "BIND_EMAIL", "code": "995314", "date": 1794057600000}
```
`type`:REGISTER:注册 RESET_PWD:重置密码 BIND_EMAIL:绑定邮箱。没有开启 `--mock-email`,或者不是从本机(127.0.0.1)访问时返回404。

## 和老版本(Kotlin版 /client/**)的区别

- 不再使用 `_token`、`_client`、`_versionName` 参数,登录票据放在请求头里,设备信息只在登录时提交。
- 不再需要 `set_login_info`,服务端校验登录票据时自动记录最后在线时间。
- 每台设备一个登录票据,可以多台设备同时登录。
- 密码不再由客户端先做MD5。
- 注册和重置密码分成两个接口;去掉了没有实现的手机号登录。
- 曲库搜索和采集平台搜索分成两个接口,客户端可以先显示曲库的结果。
- 歌曲统一为一种结构,不再把空的歌手、专辑替换成"未知"。
- 推荐歌单不再需要 `colNum` 参数和 `hashId`。
- 客户端编号统一为 `clientFlag`(0:WEB 1:Android 2:IOS 3:Windows 4:Mac 5:Linux),检查更新、意见反馈也使用这个编号(老版本是 1:Windows 2:Mac 3:Linux 4:Android 5:Ios)。
- 分享链接直接使用歌曲ID,去掉了 `decode_param`。
- 只能查看自己的歌单和推荐的歌单(老版本知道ID就能查看任何人的歌单)。
