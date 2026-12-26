"""Close only the benchmark's child process, outside the measured interval."""
import subprocess


def close_player(process, request_close):
    """Allow Fio's 7-second watchdog and cleanup to finish. Never score a kill."""
    status = process.poll()
    if status is not None:
        raise RuntimeError(f"Player exited before the close request (status {status})")
    if request_close():
        try:
            status = process.wait(timeout=12)
        except subprocess.TimeoutExpired:
            reason = "Player did not exit within 12 seconds of WM_CLOSE"
        else:
            if status == 2:
                raise RuntimeError("Fio's shutdown watchdog expired (status 2)")
            if status:
                raise RuntimeError(f"Player shutdown failed (status {status})")
            return
    else:
        reason = "Could not deliver WM_CLOSE to the trial window"

    if process.poll() is None:
        process.kill()
        # Never start another trial alongside an unconfirmed process. Let a
        # second TimeoutExpired escape the benchmark's per-trial error handler.
        process.wait(timeout=15)
        reason += " and forced termination was required"
    raise RuntimeError(reason)
