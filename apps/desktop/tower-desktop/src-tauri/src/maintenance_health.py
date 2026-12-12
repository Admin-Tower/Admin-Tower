"""Read-only application probes from the managed host."""
import subprocess
import sys
import urllib.error
import urllib.request


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


def main():
    kind, target = sys.argv[1:]
    if kind == "service":
        try:
            result = subprocess.run(
                ["/usr/bin/systemctl", "is-active", "--quiet", "--", target],
                timeout=5, check=False,
            )
        except subprocess.TimeoutExpired:
            print("service check timed out")
            return
        print("active" if result.returncode == 0 else "service is not active")
        return
    if kind != "http":
        return
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect())
    try:
        # Keep body and headers out of the Ansible log.
        with opener.open(target, timeout=5) as response:
            print("healthy" if 200 <= response.status < 300 else "unexpected HTTP status")
    except urllib.error.HTTPError as error:
        print(f"HTTP {error.code}")
    except urllib.error.URLError as error:
        print("HTTP request timed out" if isinstance(error.reason, TimeoutError) else "HTTP connection failed")
    except TimeoutError:
        print("HTTP request timed out")
    except (OSError, ValueError):
        print("HTTP connection failed")


if __name__ == "__main__":
    main()
