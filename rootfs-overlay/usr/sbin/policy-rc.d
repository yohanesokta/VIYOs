#!/bin/sh
# Prevent Debian maintainer scripts (invoke-rc.d) from starting daemons outside runitrsd.
# Exit code 101 instructs invoke-rc.d that action is not allowed by policy.
exit 101
