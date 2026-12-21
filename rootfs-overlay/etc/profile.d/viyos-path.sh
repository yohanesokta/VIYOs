# Ensure /sbin and /usr/sbin are in PATH for all users on VIYOs
case ":${PATH}:" in
    *:/usr/sbin:*) ;;
    *) PATH="${PATH}:/usr/local/sbin:/usr/sbin:/sbin" ;;
esac
export PATH
