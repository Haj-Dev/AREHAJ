import 'package:flutter/material.dart';

import '../api_client.dart';

final RegExp _emailRe = RegExp(r'^[^\s@]+@[^\s@]+\.[^\s@]+$');

enum LoginStatus { idle, submitting, success, error }

class LoginPayload {
  final String email;
  final String password;

  const LoginPayload({required this.email, required this.password});
}

class LoginPage extends StatefulWidget {
  final Future<void> Function(LoginPayload payload)? onSubmit;

  const LoginPage({super.key, this.onSubmit});

  @override
  State<LoginPage> createState() => _LoginPageState();
}

class _LoginPageState extends State<LoginPage> {
  final _emailCtrl = TextEditingController();
  final _passwordCtrl = TextEditingController();
  final _serverCtrl = TextEditingController(
    text: ApiClient.instance.serverUrl,
  );
  final _emailFocus = FocusNode();
  final _passwordFocus = FocusNode();

  bool _showPassword = false;
  bool _emailTouched = false;
  bool _passwordTouched = false;
  LoginStatus _status = LoginStatus.idle;
  String _errorMessage = '';

  @override
  void initState() {
    super.initState();
    _serverCtrl.addListener(_onFieldChanged);
    _emailCtrl.addListener(_onFieldChanged);
    _passwordCtrl.addListener(_onFieldChanged);
    _emailFocus.addListener(() {
      if (!_emailFocus.hasFocus) setState(() => _emailTouched = true);
    });
    _passwordFocus.addListener(() {
      if (!_passwordFocus.hasFocus) setState(() => _passwordTouched = true);
    });
  }

  void _onFieldChanged() => setState(() {});

  @override
  void dispose() {
    _serverCtrl.removeListener(_onFieldChanged);
    _emailCtrl.removeListener(_onFieldChanged);
    _passwordCtrl.removeListener(_onFieldChanged);
    _emailCtrl.dispose();
    _passwordCtrl.dispose();
    _serverCtrl.dispose();
    _emailFocus.dispose();
    _passwordFocus.dispose();
    super.dispose();
  }

  String? get _emailError =>
      _emailTouched && !_emailRe.hasMatch(_emailCtrl.text)
          ? 'Enter a valid email address'
          : null;

  String? get _passwordError => _passwordTouched && _passwordCtrl.text.isEmpty
      ? 'Password is required'
      : null;

  bool get _serverValid {
    final server = _serverCtrl.text.trim();
    if (server.isEmpty) return false;
    final uri = Uri.tryParse(
      server.contains('://') ? server : 'http://$server',
    );
    return uri != null && uri.host.isNotEmpty;
  }

  String? get _serverError => _serverCtrl.text.isNotEmpty && !_serverValid
      ? 'Enter a valid address (e.g. 192.168.1.20:8080)'
      : null;

  bool get _canSubmit =>
      _serverValid &&
      _emailRe.hasMatch(_emailCtrl.text) &&
      _passwordCtrl.text.isNotEmpty &&
      _status != LoginStatus.submitting;

  Future<void> _handleSubmit() async {
    setState(() {
      _emailTouched = true;
      _passwordTouched = true;
    });
    if (!_canSubmit) return;

    setState(() {
      _status = LoginStatus.submitting;
      _errorMessage = '';
    });

    try {
      final onSubmit = widget.onSubmit;
      if (onSubmit != null) {
        await onSubmit(
          LoginPayload(email: _emailCtrl.text, password: _passwordCtrl.text),
        );
      } else {
        ApiClient.instance.setServer(_serverCtrl.text);
        await ApiClient.instance.login(_emailCtrl.text, _passwordCtrl.text);
      }
      if (!mounted) return;
      setState(() => _status = LoginStatus.success);
      Navigator.of(context).pushReplacementNamed('/dashboard');
    } on ApiException catch (error) {
      if (!mounted) return;
      setState(() {
        _status = LoginStatus.error;
        _errorMessage = error.message;
      });
    } catch (error) {
      debugPrint('$error');
      if (!mounted) return;
      setState(() {
        _status = LoginStatus.error;
        _errorMessage = "Couldn't reach the server. Try again later.";
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      body: LayoutBuilder(
        builder: (context, constraints) {
          final wide = constraints.maxWidth >= 800;
          return Row(
            children: [
              if (wide) const Expanded(child: _BriefPanel()),
              Expanded(child: _buildFormPanel(context)),
            ],
          );
        },
      ),
    );
  }

  Widget _buildFormPanel(BuildContext context) {
    final theme = Theme.of(context);
    return SafeArea(
      child: Center(
        child: SingleChildScrollView(
          padding: const EdgeInsets.all(24),
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 420),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Text('Welcome back', style: theme.textTheme.headlineMedium),
                const SizedBox(height: 8),
                Text(
                  'Sign in to your AREHAJ account.',
                  style: theme.textTheme.bodyLarge,
                ),
                const SizedBox(height: 24),
                if (_status == LoginStatus.error)
                  _Banner(message: _errorMessage, isError: true),
                if (_status == LoginStatus.success)
                  const _Banner(
                    message: 'Signed in successfully.',
                    isError: false,
                  ),
                TextField(
                  key: const Key('login-server-field'),
                  controller: _serverCtrl,
                  keyboardType: TextInputType.url,
                  autocorrect: false,
                  textInputAction: TextInputAction.next,
                  decoration: InputDecoration(
                    labelText: 'Server address',
                    hintText: '192.168.1.20:8080',
                    helperText: 'IP of the computer running the backend',
                    errorText: _serverError,
                    border: const OutlineInputBorder(),
                  ),
                ),
                const SizedBox(height: 16),
                TextField(
                  key: const Key('login-email-field'),
                  controller: _emailCtrl,
                  focusNode: _emailFocus,
                  autofocus: true,
                  keyboardType: TextInputType.emailAddress,
                  autofillHints: const [AutofillHints.email],
                  textInputAction: TextInputAction.next,
                  decoration: InputDecoration(
                    labelText: 'Email',
                    hintText: 'you@company.com',
                    errorText: _emailError,
                    border: const OutlineInputBorder(),
                  ),
                ),
                const SizedBox(height: 16),
                TextField(
                  key: const Key('login-password-field'),
                  controller: _passwordCtrl,
                  focusNode: _passwordFocus,
                  obscureText: !_showPassword,
                  autofillHints: const [AutofillHints.password],
                  textInputAction: TextInputAction.done,
                  onSubmitted: (_) {
                    if (_canSubmit) _handleSubmit();
                  },
                  decoration: InputDecoration(
                    labelText: 'Password',
                    hintText: 'Enter your password',
                    errorText: _passwordError,
                    border: const OutlineInputBorder(),
                    suffixIcon: TextButton(
                      onPressed: () =>
                          setState(() => _showPassword = !_showPassword),
                      child: Text(_showPassword ? 'Hide' : 'Show'),
                    ),
                  ),
                ),
                const SizedBox(height: 24),
                FilledButton(
                  onPressed: _canSubmit ? _handleSubmit : null,
                  child: Padding(
                    padding: const EdgeInsets.symmetric(vertical: 14),
                    child: Text(
                      _status == LoginStatus.submitting
                          ? 'Signing in…'
                          : 'Sign in',
                    ),
                  ),
                ),
                const SizedBox(height: 8),
                TextButton(
                  onPressed: () =>
                      Navigator.of(context).pushReplacementNamed('/register'),
                  child: const Text("Don't have an account? Create one"),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _BriefPanel extends StatelessWidget {
  const _BriefPanel();

  @override
  Widget build(BuildContext context) {
    return Container(
      color: const Color(0xFF111827),
      alignment: Alignment.center,
      child: const Text(
        'AREHAJ',
        style: TextStyle(
          color: Colors.white,
          fontSize: 32,
          fontWeight: FontWeight.bold,
          letterSpacing: 4,
        ),
      ),
    );
  }
}

class _Banner extends StatelessWidget {
  final String message;
  final bool isError;

  const _Banner({required this.message, required this.isError});

  @override
  Widget build(BuildContext context) {
    final color = isError ? Colors.red : Colors.green;
    return Container(
      margin: const EdgeInsets.only(bottom: 16),
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: color.withValues(alpha: 0.1),
        border: Border.all(color: color),
        borderRadius: BorderRadius.circular(8),
      ),
      child: Semantics(
        liveRegion: true,
        child: Text(message, style: TextStyle(color: color.shade800)),
      ),
    );
  }
}
