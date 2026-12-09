// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.
package id.haonlabs.tenkai

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.app.RemoteInput

/** The pairing code typed into Tenkai's notification while Settings shows it. */
class PairReplyReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    val code = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(KEY)?.toString() ?: return
    TenkaiPlugin.instance?.pair(code)
  }

  companion object {
    const val KEY = "code"
  }
}
