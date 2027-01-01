package dz.kwadro.ferrodeck

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.os.PowerManager

/** Tells Android that terminals are running, so it does not stop them in the background. */
class KeepAlive : Service() {
    private var awake: PowerManager.WakeLock? = null

    override fun onBind(intent: Intent?) = null

    @android.annotation.SuppressLint("WakelockTimeout")
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        getSystemService(NotificationManager::class.java)
            .createNotificationChannel(NotificationChannel("run", "Running terminals", NotificationManager.IMPORTANCE_LOW))
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        startForeground(1, Notification.Builder(this, "run")
            .setSmallIcon(R.drawable.mark)
            .setContentTitle("Terminals are running")
            .setContentIntent(open)
            .build())
        // Only after the user turned on "Keep running": it costs battery while a terminal is open.
        val power = getSystemService(PowerManager::class.java)
        if (awake == null && power.isIgnoringBatteryOptimizations(packageName))
            awake = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "pocketdev:terminals").apply { acquire() }
        return START_NOT_STICKY
    }

    override fun onDestroy() { awake?.release(); super.onDestroy() }
}

/**
 * The root way to stay running. Shown in full and approved before it runs.
 * Infinix, Tecno and itel phones freeze every app that is not on a list in the system. A small module adds this app at
 * each start, from the phone's own current list; a module that already replaces the list gets the line instead.
 * It works after a restart, and turning the module off undoes it.
 * Android also stops background apps' child processes past a limit, and each Claude uses about five. That limit is
 * turned off for the whole phone; "settings delete global settings_enable_monitor_phantom_procs" puts it back.
 */
const val STAY_AS_ROOT = """P=dz.kwadro.ferrodeck
dumpsys deviceidle whitelist +${'$'}P
cmd appops set ${'$'}P RUN_ANY_IN_BACKGROUND allow
am set-standby-bucket ${'$'}P active
settings put global settings_enable_monitor_phantom_procs false
J=/system_ext/etc/vconfig/tranusf/config/hiber/hiber.json
M=/data/adb/modules/pocketdev-keepalive
[ -f ${'$'}J ] || exit 0
[ -d /data/adb/modules ] || exit 3
ls /data/adb/modules >/dev/null || exit 4
OLD=${'$'}(find /data/adb/modules -name hiber.json -not -path "${'$'}M/*" | head -n 1)
if [ -n "${'$'}OLD" ]; then
  grep -q "\"${'$'}P\"" "${'$'}OLD" || sed -i "1,/\"whitePackages\"/s/\"whitePackages\": *\[/& \"${'$'}P\",/" "${'$'}OLD"
  grep -q "\"${'$'}P\"" "${'$'}OLD" || exit 4
  exit 10
fi
mkdir -p ${'$'}M || exit 4
cat > ${'$'}M/module.prop <<'EOF'
id=pocketdev-keepalive
name=Pocket Dev: keep running
version=1
versionCode=1
author=Pocket Dev
description=Stops the phone from freezing Pocket Dev in the background.
EOF
cat > ${'$'}M/post-fs-data.sh <<'EOF'
P=dz.kwadro.ferrodeck
J=/system_ext/etc/vconfig/tranusf/config/hiber/hiber.json
N=${'$'}{0%/*}/hiber.new
grep -q "\"${'$'}P\"" ${'$'}J && exit 0
sed "1,/\"whitePackages\"/s/\"whitePackages\": *\[/& \"${'$'}P\",/" ${'$'}J > ${'$'}N
grep -q "\"${'$'}P\"" ${'$'}N || exit 0
chmod 644 ${'$'}N
chcon ${'$'}(stat -c %C ${'$'}J) ${'$'}N
mount -o bind ${'$'}N ${'$'}J
EOF
grep -q "^mount" ${'$'}M/post-fs-data.sh && grep -q "^id=" ${'$'}M/module.prop || exit 4
exit 10"""
